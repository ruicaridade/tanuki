import asyncio
import hmac
import json
import os
import tempfile
from collections.abc import AsyncGenerator, Mapping
from contextlib import asynccontextmanager
from datetime import datetime, timedelta
from typing import ClassVar, override
from unittest import IsolatedAsyncioTestCase
from unittest.mock import patch
from uuid import UUID, uuid7

import anyio
import httpx2
from cryptography.hazmat.primitives import serialization
from cryptography.hazmat.primitives.asymmetric import rsa
from dbos import DBOS
from pydantic import SecretStr

from tanuki.app import Tanuki
from tanuki.lib.clock import utc_now
from tanuki.lib.context import TanukiContext
from tanuki.lib.dependencies import get_optional_user
from tanuki.lib.engine.events import EventSink
from tanuki.lib.engine.injection import inject
from tanuki.lib.settings import TanukiSettings
from tanuki.lib.state import get_tanuki
from tanuki.plugin.base import Plugin
from tanuki.plugin.roles import SandboxPlugin
from tanuki.plugins.automation.maintenance import deadlines
from tanuki.plugins.automation.maintenance import plugin as maintenance_plugin
from tanuki.plugins.automation.maintenance.events import (
    FailureDetected,
    RunCheckRequested,
    ScheduleCheckRequested,
)
from tanuki.plugins.automation.maintenance.plugin import MaintenancePlugin
from tanuki.plugins.automation.maintenance.schema import RecoveryDetail
from tanuki.plugins.automation.schedules.events import ScheduleTriggered
from tanuki.plugins.automation.schedules.plugin import SchedulesPlugin
from tanuki.plugins.automation.schedules.service import WorkflowScheduleService
from tanuki.plugins.automation.workflows import execution
from tanuki.plugins.automation.workflows.dependencies import get_workflows
from tanuki.plugins.automation.workflows.errors import InvalidWorkflowError
from tanuki.plugins.automation.workflows.events import (
    NotificationDelivered,
    StepBlocked,
)
from tanuki.plugins.automation.workflows.plugin import WorkflowsPlugin
from tanuki.plugins.automation.workflows.schema import (
    EventMessageCreate,
    StateUpdate,
    WorkflowPlan,
)
from tanuki.plugins.infrastructure.code_interpreter.service import CommandResult
from tanuki.plugins.integrations.github.plugin import GithubPlugin
from tanuki.plugins.integrations.github.settings import GithubSettings
from tanuki.plugins.integrations.google_drive.plugin import GoogleDrivePlugin
from tanuki.plugins.integrations.linear.plugin import LinearPlugin
from tanuki.plugins.integrations.sentry.events import SentryIssueRegressed
from tanuki.plugins.integrations.sentry.plugin import SentryPlugin
from tanuki.plugins.integrations.sentry.schema import SentryWebhook
from tanuki.proto import SupportsCommands, WorkspaceCommand
from tanuki.queries import bot as bots
from tanuki.queries import user as users
from tanuki.schema.events.api import ApiMessageReceived
from tanuki.schema.events.base import Event, PersonalEvent
from tanuki.schema.events.bot import BotTurnRequested, TurnDelivery
from tanuki.schema.subscription import SubscriptionCondition, SubscriptionFilter, SubscriptionOperator
from tanuki.schema.workflow import WorkflowCodePolicy, WorkflowStepRun
from tanuki_protocol.runtime import Assignment
from tests.worker import Provider

DOCUMENT = "https://docs.google.com/document/d/doc/edit"
PULL_REQUEST = "https://github.com/acme/tools/pull/42"
ISSUE = "https://linear.app/acme/issue/ENG-12"
WORKFLOWS = "/plugins/workflows/bots/geppetto"
FORMAT = """
from pathlib import Path

def main(inputs):
    Path("marker").write_text("first step")
    return "# " + inputs[0]["result"]["text"]
"""
JOIN = """
from pathlib import Path

def main(inputs):
    assert not Path("marker").exists()
    assert [item["step_id"] for item in inputs] == ["linear", "github", "document"]
    linear, github, document = [item["result"] for item in inputs]
    assert linear["data"]["comment_id"] == "lc"
    assert github["data"]["comment_id"] == 123
    assert document["files"][0]["identifier"] == "doc"
    return " ".join(item["result"]["text"] for item in inputs)
"""


class CapacityMeasured(PersonalEvent):
    type: ClassVar[str] = "bikes.capacity.measured"
    trigger_fields: ClassVar[tuple[str, ...]] = ("free",)
    free: int


class BikesPlugin(Plugin):
    name = "bikes"
    events = (CapacityMeasured,)


class Model(Provider):
    @override
    async def respond(self, assignment: Assignment, client: httpx2.AsyncClient) -> str:
        instruction = assignment.instructions
        if instruction.startswith("Derive independent"):
            return json.dumps(
                {
                    "exact": True,
                    "rule": "conditional",
                    "event_type": CapacityMeasured.type,
                    "cases": [
                        {"fields": [{"name": "free", "value": 1}], "outputs": ["LOW"], "boundary": True},
                        {"fields": [{"name": "free", "value": 4}], "outputs": []},
                    ],
                }
            )
        if instruction.startswith("You maintain this workflow"):
            if not assignment.isolated or assignment.builtin_tools:
                raise AssertionError("Repair model received tools")
            answer = json.dumps(
                {"reason": "Return a bare label", "step_id": "decide", "instruction": "Only labels"}
            )
        elif instruction == "Only labels":
            if not assignment.isolated or assignment.builtin_tools:
                raise AssertionError("Decision model received tools")
            answer = "LOW" if "low sample" in assignment.text or '"free": 1' in assignment.text else "OK"
        else:
            answer = "Draft"
        return answer


class LocalCommands(SupportsCommands):
    def __init__(self, directory: anyio.Path) -> None:
        self.directory = directory

    @override
    async def run(
        self,
        command: WorkspaceCommand,
        *,
        shell: bool = False,
        env: Mapping[str, str] | None = None,
        timeout: float | None = None,
    ) -> CommandResult:
        async with asyncio.timeout(timeout):
            result = await anyio.run_process(command=command, cwd=self.directory, env=env, check=False)
        return CommandResult(
            exit_code=result.returncode, stdout=result.stdout.decode(), stderr=result.stderr.decode()
        )


class LocalSandbox(SandboxPlugin):
    name = "local"
    workflow_code = WorkflowCodePolicy(isolation="local", network=True)

    def __init__(self, folder: anyio.Path) -> None:
        self.folder = folder

    @asynccontextmanager
    @override
    async def workflow_workspace(self) -> AsyncGenerator[SupportsCommands]:
        directory = self.folder / uuid7().hex
        await directory.mkdir()
        yield LocalCommands(directory=directory)


class WorkflowOutputs(IsolatedAsyncioTestCase):
    async def _respond(self, request: httpx2.Request) -> httpx2.Response:
        path = request.url.path
        if path.endswith("/token"):
            return httpx2.Response(200, json={"access_token": "fake", "expires_in": 7200})
        if request.url.host == "sentry.io":
            return httpx2.Response(200, json=[])
        if request.url.host in {"api.github.com", "api.githubcopilot.com"}:
            return self._github(request=request)
        if request.url.host in {"api.linear.app", "mcp.linear.app"}:
            return self._linear(request=request)
        return self._drive(request=request)

    def _github(self, request: httpx2.Request) -> httpx2.Response:
        path = request.url.path
        if path == "/app/installations":
            return httpx2.Response(200, json=[{"id": 1, "account": {"login": "acme"}}])
        if path == "/app/installations/1/access_tokens":
            return httpx2.Response(201, json={"token": "fake", "expires_at": "2099-01-01T00:00:00Z"})
        if path == "/mcp/":
            return self._mcp(request=request)
        raise AssertionError(path)

    def _linear(self, request: httpx2.Request) -> httpx2.Response:
        path = request.url.path
        if path == "/graphql":
            variables = json.loads(request.content)["variables"]
            if "input" in variables:
                self.comments.append(variables["input"]["body"])
                return httpx2.Response(
                    200,
                    json={
                        "data": {
                            "commentCreate": {
                                "success": True,
                                "comment": {"id": "lc", "url": ISSUE + "#comment"},
                            }
                        }
                    },
                )
            self.assertEqual(variables["id"], "ENG-12")
            return httpx2.Response(
                200,
                json={
                    "data": {
                        "issue": {
                            "id": "i1",
                            "title": "Task",
                            "identifier": "ENG-12",
                            "team": {"id": "t1", "key": "ENG"},
                            "url": ISSUE,
                        }
                    }
                },
            )
        if request.url.host == "mcp.linear.app":
            return self._mcp(request=request)
        raise AssertionError(path)

    def _mcp(self, request: httpx2.Request) -> httpx2.Response:
        if request.method != "POST":
            return httpx2.Response(405)
        message = json.loads(request.content)
        if "id" not in message:
            return httpx2.Response(202)
        if message["method"] == "initialize":
            result = {
                "protocolVersion": message["params"]["protocolVersion"],
                "capabilities": {"tools": {}},
                "serverInfo": {"name": "test", "version": "1"},
            }
        elif message["method"] == "tools/call":
            self.assertEqual(message["params"]["name"], "add_issue_comment")
            arguments = message["params"]["arguments"]
            self.assertEqual(
                (arguments["owner"], arguments["repo"], arguments["issue_number"]), ("acme", "tools", 42)
            )
            self.comments.append(arguments["body"])
            result = {
                "content": [],
                "structuredContent": {"id": "123", "html_url": PULL_REQUEST + "#comment"},
            }
        else:
            result = {"tools": []}
        return httpx2.Response(200, json={"jsonrpc": "2.0", "id": message["id"], "result": result})

    def _drive(self, request: httpx2.Request) -> httpx2.Response:
        path = request.url.path
        if path == "/drive/v3/files/inbox":
            return httpx2.Response(
                200,
                json={
                    "id": "inbox",
                    "name": "Inbox",
                    "mimeType": "application/vnd.google-apps.folder",
                    "driveId": "shared",
                },
            )
        if path == "/upload/drive/v3/files":
            self.documents.append(request.content)
            return httpx2.Response(
                200,
                json={
                    "id": "doc",
                    "name": "Report",
                    "mimeType": "application/vnd.google-apps.document",
                    "webViewLink": DOCUMENT,
                    "driveId": "shared",
                    "parents": ["inbox"],
                },
            )
        raise AssertionError(path)

    async def test_output_branches(self) -> None:
        self.comments: list[str] = []
        self.documents: list[bytes] = []
        email = f"{uuid7()}@example.org"
        settings = TanukiSettings(
            database_url=os.environ["TANUKI_CHECK_DATABASE_URL"],
            admin_emails=(email,),
            version=uuid7().hex,
            secret_key=SecretStr(uuid7().hex),
            default_model_id="test:local",
        )
        application = Tanuki(settings=settings)
        transport = httpx2.MockTransport(self._respond)
        workflows = WorkflowsPlugin()
        with tempfile.TemporaryDirectory() as directory:
            folder = anyio.Path(directory)
            application.register(plugin=Model(folder=folder, phase="normal"))
            application.register(plugin=LocalSandbox(folder=folder))
            application.register(plugin=BikesPlugin())
            application.register(plugin=SchedulesPlugin())
            application.register(
                plugin=GithubPlugin(
                    settings=GithubSettings(mcp_url="https://api.githubcopilot.com/mcp/"), transport=transport
                )
            )
            application.register(plugin=LinearPlugin(transport=transport))
            application.register(plugin=GoogleDrivePlugin(transport=transport))
            self.signing_key = uuid7().hex
            self.installation = uuid7()
            sentry = SentryPlugin(transport=transport)
            sentry.webhook = SentryWebhook(
                client_secret=SecretStr(self.signing_key),
                installation_id=self.installation,
                organization="acme",
            )
            application.register(plugin=sentry)
            application.register(plugin=workflows)
            application.register(plugin=MaintenancePlugin(repair_attempts=1, repair_cooldown=timedelta()))
            app = application.api()
            async with asyncio.timeout(150), app.router.lifespan_context(app):
                tanuki = workflows.started
                app.dependency_overrides[get_tanuki] = lambda: tanuki
                async with tanuki.session_factory() as db:
                    started = await tanuki.event_store.find_event(
                        db=db, key=f"tanuki.started:{tanuki.version}"
                    )
                    if started is None:
                        self.fail("Missing startup event")
                    await DBOS.get_result_async(workflow_id=f"{started.id}:bots.sync_builtins")
                    await users.create_user(db=db, email=email)
                    admin = await users.get_user_by_email(db=db, email=email)
                    bot = await bots.get_bot(db=db, name="geppetto")
                    await db.commit()
                app.dependency_overrides[get_optional_user] = lambda: admin
                async with httpx2.AsyncClient(
                    transport=httpx2.ASGITransport(app=app), base_url="http://test"
                ) as client:
                    await self._connect(client=client, bot_id=bot.id)
                    await self._run_graph(client=client, tanuki=tanuki, bot_id=bot.id)
                    with patch.object(deadlines, "RUN_GRACE", timedelta(seconds=10)):
                        await self._direct(client=client, tanuki=tanuki)
                        await self._scheduled_turns(client=client, tanuki=tanuki)
                    await self._simulate(tanuki=tanuki, email=email)
                    await self._regression(client=client, tanuki=tanuki, bot_id=bot.id)
                    await self._alert(client=client, tanuki=tanuki, bot_id=bot.id, sentry=sentry)
                    await self._repair(client=client, tanuki=tanuki, email=email)
                    await self._personal_event(
                        client=client, plugin=workflows, user_id=admin.id, bot_id=bot.id
                    )

    async def _repair(self, client: httpx2.AsyncClient, tanuki: TanukiContext, email: str) -> None:
        async with tanuki.session_factory.begin() as db:
            bot = await bots.get_bot(db=db, name="geppetto")
            user = await users.get_user_by_email(db=db, email=email)
            plan = WorkflowPlan.model_validate(
                {
                    "title": "Bike alert",
                    "event_type": CapacityMeasured.type,
                    "activate": True,
                    "filter": {},
                    "graph": {
                        "steps": [
                            {"id": "trigger", "kind": "trigger"},
                            {
                                "id": "decide",
                                "kind": "agent",
                                "inputs": ["trigger"],
                                "bot_id": bot.id,
                                "instruction": "Broken prefix",
                                "examples": [
                                    {"input": "low sample", "expected": "LOW"},
                                    {"input": "high sample", "expected": "OK"},
                                ],
                            },
                            {
                                "id": "notice",
                                "kind": "output",
                                "delivery": "notification",
                                "inputs": ["decide"],
                                "input_conditions": {
                                    "decide": {"field": "text", "operator": "equals", "value": "LOW"}
                                },
                            },
                        ]
                    },
                }
            )
            origin = ApiMessageReceived(
                bot_id=bot.id,
                user_id=user.id,
                session_id="repair",
                text="Notify LOW when fewer than three docks are free.",
            )
            await tanuki.event_store.append(db=db, events=[origin])
            request = BotTurnRequested(
                bot_id=bot.id,
                origin_event_id=origin.id,
                origin_plugin=None,
                conversation_key=origin.conversation_key,
                delivery=TurnDelivery.ORIGIN,
                initiator_user_id=user.id,
                subscription_id=None,
                actor_id=user.actor_id,
                memory_actor_id="private",
                instruction=None,
            )
            sink = EventSink(db=db, store=tanuki.event_store, cause=request)
            async with inject(provider=get_workflows, tanuki=tanuki, events=sink) as workflows:
                draft = await workflows.create_for_bot(bot=bot, user=user, plan=plan)
            self.assertTrue(draft.draft and draft.verification_pending)

        path = f"/plugins/maintenance/{draft.subscription.id}/recovery"
        async with asyncio.timeout(40):
            while True:
                response = await client.get(path)
                detail = RecoveryDetail.model_validate(response.json())
                if detail.status == "workflows.repair.applied":
                    break
                await asyncio.sleep(0.3)
        self.assertNotEqual(detail.workflow_id, draft.subscription.id)
        self.assertEqual(detail.attempts, 1)
        kinds = [entry.event_type for entry in detail.events]
        self.assertEqual(kinds.count("workflows.probe.requested"), 3)
        self.assertEqual(kinds.count("workflows.simulation.completed"), 2)
        self.assertEqual(kinds.count("workflows.repair.requested"), 1)
        self.assertNotIn("workflows.repair.exhausted", kinds)
        notices = await client.get("/plugins/workflows/notifications")
        self.assertFalse(any(item["text"] == "LOW" for item in notices.json()))

        with patch.object(maintenance_plugin, "RUN_GRACE", timedelta(seconds=8)):
            async with tanuki.session_factory.begin() as db:
                event = CapacityMeasured(user_id=user.id, free=1)
                await tanuki.event_store.append(db=db, events=[event])
            await DBOS.get_result_async(workflow_id=f"{event.id}:maintenance.watch:{detail.workflow_id}")
        async with asyncio.timeout(25):
            while True:
                result = RecoveryDetail.model_validate((await client.get(path)).json())
                if result.status == "workflows.repair.verified":
                    break
                await asyncio.sleep(0.4)
        self.assertEqual(result.correlation_id, detail.correlation_id)
        notices = await client.get("/plugins/workflows/notifications")
        self.assertEqual([item["text"] for item in notices.json()].count("LOW"), 1)

    async def _personal_event(
        self, client: httpx2.AsyncClient, plugin: WorkflowsPlugin, user_id: UUID, bot_id: UUID
    ) -> None:
        tanuki = plugin.started
        draft = {
            "title": "Track notifications",
            "subscription": {"event_type": NotificationDelivered.type, "delivery": "none", "filter": {}},
            "graph": {
                "steps": [
                    {"kind": "trigger", "id": "event", "text": "Received"},
                    {"kind": "output", "id": "record", "delivery": "activity", "inputs": ["event"]},
                ]
            },
        }
        created = await client.post(WORKFLOWS, json=draft)
        self.assertEqual(created.status_code, 201, created.text)
        identifier = UUID(created.json()["subscription"]["id"])
        event = NotificationDelivered(
            user_id=user_id, bot_id=bot_id, workflow_id=uuid7(), title="Update", text="Ready"
        )
        async with tanuki.session_factory.begin() as db:
            for change in ({"watchdog": True}, {"user_id": uuid7()}):
                self.assertFalse(await plugin.match(db=db, event=event.model_copy(update=change)))
            await tanuki.event_store.append(db=db, events=[event])

        await DBOS.get_result_async(workflow_id=f"{event.id}:maintenance.watch:{identifier}")
        async with tanuki.session_factory() as db:
            deadline = await tanuki.event_store.find_event(
                db=db, key=f"{RunCheckRequested.type}:{identifier}:{event.id}"
            )
        self.assertIsInstance(deadline, RunCheckRequested)

    async def _simulate(self, tanuki: TanukiContext, email: str) -> None:
        async with tanuki.session_factory() as db:
            bot = await bots.get_bot(db=db, name="geppetto")
            user = await users.get_user_by_email(db=db, email=email)
            sink = EventSink(db=db, store=tanuki.event_store)
            async with inject(provider=get_workflows, tanuki=tanuki, events=sink) as workflows:
                for project in ("other", "api"):
                    plan = EventMessageCreate(
                        title="Monitor",
                        text="Regression",
                        event_type=SentryIssueRegressed.type,
                        filter=SubscriptionFilter(
                            conditions=[
                                SubscriptionCondition(
                                    field="project", operator=SubscriptionOperator.EQUALS, value=project
                                )
                            ]
                        ),
                    ).plan()
                    if project == "other":
                        with self.assertRaises(InvalidWorkflowError):
                            await workflows.create_for_bot(bot=bot, user=user, plan=plan)
                        continue
                    draft = await workflows.create_for_bot(bot=bot, user=user, plan=plan)
                    self.assertTrue(draft.draft)
                    active = await workflows.activate_for_bot(
                        bot=bot, user=user, draft_id=draft.subscription.id
                    )
                    self.assertFalse(active.draft)
                    for result in (draft, active):
                        if result.simulation is None:
                            self.fail("Missing automatic simulation")
                        self.assertEqual(result.simulation.runs[0].outputs, ["send"])

    async def _alert(
        self, client: httpx2.AsyncClient, tanuki: TanukiContext, bot_id: UUID, sentry: SentryPlugin
    ) -> None:
        sentry.webhook = SentryWebhook(
            client_secret=SecretStr(self.signing_key),
            installation_id=self.installation,
            organization="acme",
            regression_rule="Reopened",
        )
        identifier = uuid7().hex
        key = f"sentry.issue.regressed:{bot_id}:{self.installation}:56:{identifier}"
        for rule in ("First seen", "Reopened"):
            body = json.dumps(
                {
                    "action": "triggered",
                    "installation": {"uuid": str(self.installation)},
                    "data": {
                        "triggered_rule": rule,
                        "event": {
                            "event_id": identifier,
                            "issue_id": "56",
                            "url": f"https://sentry.io/api/0/projects/acme/api/events/{identifier}/",
                            "tags": [["environment", "staging"]],
                        },
                    },
                }
            ).encode()
            response = await client.post(
                "/events/sentry",
                content=body,
                headers={
                    "Sentry-Hook-Resource": "event_alert",
                    "Sentry-Hook-Signature": hmac.digest(self.signing_key.encode(), body, "sha256").hex(),
                },
            )
            self.assertEqual(response.status_code, 200, response.text)
            async with tanuki.session_factory() as db:
                source = await tanuki.event_store.find_event(db=db, key=key)
                if rule == "First seen":
                    self.assertIsNone(source)
                elif isinstance(source, SentryIssueRegressed):
                    self.assertEqual(source.environment, "staging")
                    self.assertEqual(source.project, "api")
                else:
                    self.fail("Missing alert event")

    async def _regression(self, client: httpx2.AsyncClient, tanuki: TanukiContext, bot_id: UUID) -> None:
        draft = {
            "title": "Reopened",
            "subscription": {
                "event_type": "sentry.issue.regressed",
                "delivery": "none",
                "filter": {
                    "conditions": [{"field": "environment", "operator": "equals", "value": "production"}]
                },
            },
            "graph": {
                "steps": [
                    {"kind": "trigger", "id": "trigger", "text": "Alert {event}"},
                    {
                        "kind": "output",
                        "id": "post",
                        "delivery": "plugin",
                        "plugin": "github",
                        "target": PULL_REQUEST,
                        "inputs": ["trigger"],
                    },
                    {"kind": "output", "id": "receipt", "delivery": "notification", "inputs": ["post"]},
                ]
            },
        }
        created = await client.post(WORKFLOWS, json=draft)
        self.assertEqual(created.status_code, 201, created.text)
        identifier = UUID(created.json()["subscription"]["id"])
        await self._state(tanuki=tanuki, identifier=identifier, bot_id=bot_id)

        async def send(
            *, project: str, environment: str | None, substatus: str, valid: bool = True, minute: int = 35
        ) -> None:
            body = json.dumps(
                {
                    "action": "unresolved",
                    "installation": {"uuid": str(self.installation)},
                    "data": {
                        "issue": {
                            "id": "42",
                            "project": {"slug": project},
                            "environment": environment,
                            "lastSeen": f"2026-12-16T12:{minute}:00Z",
                            "status": "unresolved",
                            "substatus": substatus,
                        }
                    },
                }
            ).encode()
            signature = hmac.digest(self.signing_key.encode(), body, "sha256").hex()
            response = await client.post(
                "/events/sentry",
                content=body,
                headers={
                    "Sentry-Hook-Resource": "issue",
                    "Sentry-Hook-Signature": signature if valid else "invalid",
                },
            )
            self.assertEqual(response.status_code, 200 if valid else 400, response.text)

        key = f"sentry.issue.regressed:{bot_id}:{self.installation}:42:2026-12-16T12:35:00+00:00"
        await send(project="api", environment="production", substatus="regressed", valid=False)
        await send(project="api", environment="production", substatus="new")
        await send(project="other", environment="production", substatus="regressed")
        async with tanuki.session_factory() as db:
            self.assertIsNone(await tanuki.event_store.find_event(db=db, key=key))
        for _ in range(2):
            await send(project="api", environment="production", substatus="regressed")
        async with tanuki.session_factory() as db:
            source = await tanuki.event_store.find_event(db=db, key=key)
            if not source:
                self.fail("Missing regression")
            step = WorkflowStepRun(workflow_id=identifier, run_id=source.id, step_id="receipt")
        while True:
            async with tanuki.session_factory() as db:
                receipt = await tanuki.event_store.find_event(
                    db=db, key=step.key(event_type=NotificationDelivered.type)
                )
                if receipt:
                    break
            await asyncio.sleep(0.1)
        self.assertEqual(self.comments.count("Alert Sentry issue 42 regressed in api."), 1)

        with patch.object(maintenance_plugin, "RUN_GRACE", timedelta(seconds=8)):
            for minute, target, expected, notified in (
                (36, "_deliver", "was blocked", False),
                (37, "deliver", "Completion was not confirmed", False),
                (38, "_deliver", "was blocked", True),
            ):
                with patch.object(execution, target, return_value=False):
                    await send(project="api", environment="production", substatus="regressed", minute=minute)
                    async with tanuki.session_factory() as db:
                        origin = await tanuki.event_store.find_event(
                            db=db, key=key.replace("12:35", f"12:{minute}")
                        )
                        if origin is None:
                            self.fail("Missing fault injection event")
                    await DBOS.get_result_async(workflow_id=f"{origin.id}:maintenance.watch:{identifier}")
                    async with tanuki.session_factory() as db:
                        deadline = await tanuki.event_store.find_event(
                            db=db, key=f"{RunCheckRequested.type}:{identifier}:{origin.id}"
                        )
                        if deadline is None:
                            self.fail("Missing deadline")
                    await DBOS.get_result_async(workflow_id=f"{deadline.id}:maintenance.check_run")
                    failure = await self._failure(
                        tanuki=tanuki,
                        identifier=identifier,
                        occurrence=str(origin.id),
                        notified=notified,
                    )
                    notices = await client.get("/plugins/workflows/notifications")
                    alerts = [item for item in notices.json() if str(origin.id) in item["text"]]
                    self.assertEqual(len(alerts), 1 if notified else 0)
                    self.assertIn(expected, failure.incident.failure)
        self.assertEqual(self.comments.count("Alert Sentry issue 42 regressed in api."), 1)

    async def _state(self, tanuki: TanukiContext, identifier: UUID, bot_id: UUID) -> None:
        async with tanuki.session_factory() as db:
            sink = EventSink(db=db, store=tanuki.event_store)
            async with inject(provider=get_workflows, tanuki=tanuki, events=sink) as workflows:
                saved = await workflows.state(
                    workflow_id=identifier,
                    bot_id=bot_id,
                    name="cursor",
                    change=StateUpdate(name="cursor", value="first", revision=0),
                )
                self.assertEqual(saved.revision, 1)
                await db.commit()
        async with tanuki.session_factory() as db:
            sink = EventSink(db=db, store=tanuki.event_store)
            async with inject(provider=get_workflows, tanuki=tanuki, events=sink) as workflows:
                stale = await workflows.state(
                    workflow_id=identifier,
                    bot_id=bot_id,
                    name="cursor",
                    change=StateUpdate(name="cursor", value="second", revision=0),
                )
                self.assertTrue(stale.conflict)
                self.assertEqual(stale.value, "first")
                isolated = await workflows.state(workflow_id=identifier, bot_id=uuid7(), name="cursor")
                self.assertIsNone(isolated.value)

    async def _failure(
        self, tanuki: TanukiContext, identifier: UUID, occurrence: str, notified: bool = True
    ) -> FailureDetected:
        async with asyncio.timeout(25):
            while True:
                async with tanuki.session_factory() as db:
                    failure = await tanuki.event_store.find_event(
                        db=db, key=f"workflows.failure:{identifier}:{occurrence}"
                    )
                    if isinstance(failure, FailureDetected):
                        await DBOS.get_result_async(workflow_id=f"{failure.id}:maintenance.begin_repair")
                        notice = await tanuki.event_store.find_event(
                            db=db, key=f"workflows.watchdog:{identifier}:{occurrence}"
                        )
                        if not notified:
                            self.assertIsNone(notice)
                            return failure
                        if isinstance(notice, NotificationDelivered):
                            self.assertTrue(notice.watchdog)
                            self.assertEqual(notice.user_id, failure.incident.user_id)
                            return failure
                await asyncio.sleep(0.1)

    async def _checked(self, tanuki: TanukiContext, identifier: UUID, at: datetime) -> None:
        key = f"{ScheduleCheckRequested.type}:{identifier}:{at.isoformat()}"
        while True:
            async with tanuki.session_factory() as db:
                check = await tanuki.event_store.find_event(db=db, key=key)
                if isinstance(check, ScheduleCheckRequested):
                    break
            await asyncio.sleep(0.1)
        await DBOS.get_result_async(workflow_id=f"{check.id}:maintenance.check_schedule")

    async def _scheduled_turns(self, client: httpx2.AsyncClient, tanuki: TanukiContext) -> None:
        at = utc_now() + timedelta(seconds=3)

        async def schedule() -> UUID:
            created = await client.post(
                "/plugins/schedules/bots/geppetto",
                json={"run_at": at.isoformat(), "instruction": "Run once"},
            )
            self.assertEqual(created.status_code, 201, created.text)
            return UUID(created.json()["subscription_id"])

        healthy = await schedule()
        missed = await schedule()
        wake = WorkflowScheduleService.wake

        async def selective_wake(self: WorkflowScheduleService, subscription_id: UUID, at: datetime) -> None:
            if subscription_id != missed:
                await wake(self, subscription_id=subscription_id, at=at)

        with patch.object(WorkflowScheduleService, "wake", selective_wake):
            for identifier in (healthy, missed):
                await self._checked(tanuki=tanuki, identifier=identifier, at=at)

        failure = await self._failure(tanuki=tanuki, identifier=missed, occurrence=at.isoformat())
        notices = await client.get("/plugins/workflows/notifications")
        self.assertFalse(any(str(healthy) in item["text"] for item in notices.json()))
        alerts = [item for item in notices.json() if str(missed) in item["text"]]
        self.assertEqual(len(alerts), 1)
        self.assertIn("trigger was not recorded", failure.incident.failure)
        self.assertEqual(at.isoformat(), failure.incident.occurrence)

    async def _direct(self, client: httpx2.AsyncClient, tanuki: TanukiContext) -> None:
        at = utc_now() + timedelta(seconds=3)
        draft = {
            "title": "Once",
            "graph": {
                "steps": [
                    {"kind": "trigger", "id": "timer", "text": "Release freeze starts now"},
                    {
                        "kind": "output",
                        "id": "github",
                        "delivery": "plugin",
                        "plugin": "github",
                        "target": PULL_REQUEST,
                        "inputs": ["timer"],
                    },
                    {"kind": "output", "id": "done", "delivery": "notification", "inputs": ["github"]},
                ]
            },
            "subscription": {
                "event_type": ScheduleTriggered.type,
                "delivery": "none",
                "filter": {
                    "conditions": [{"field": "run_at", "operator": "equals", "value": at.isoformat()}]
                },
            },
        }
        created = await client.post(WORKFLOWS, json=draft)
        self.assertEqual(created.status_code, 201, created.text)
        identifier = UUID(created.json()["subscription"]["id"])
        key = f"{ScheduleTriggered.type}:{identifier}:{at.isoformat()}"
        while True:
            async with tanuki.session_factory() as db:
                fired = await tanuki.event_store.find_event(db=db, key=key)
                if isinstance(fired, ScheduleTriggered):
                    self.assertGreaterEqual(fired.occurred_at, at)
                    self.assertTrue(fired.direct)
                    step = WorkflowStepRun(workflow_id=identifier, run_id=fired.id, step_id="done")
                    done = await tanuki.event_store.find_event(
                        db=db, key=step.key(event_type=NotificationDelivered.type)
                    )
                    if isinstance(done, NotificationDelivered):
                        break
            await asyncio.sleep(0.1)
        self.assertEqual(self.comments, [DOCUMENT, DOCUMENT, "Release freeze starts now"])
        self.assertEqual(done.text, PULL_REQUEST + "#comment")
        await self._checked(tanuki=tanuki, identifier=identifier, at=at)
        async with tanuki.session_factory() as db:
            self.assertIsNone(
                await tanuki.event_store.find_event(
                    db=db, key=f"workflows.watchdog:{identifier}:{at.isoformat()}"
                )
            )

    async def _connect(self, client: httpx2.AsyncClient, bot_id: UUID) -> None:
        key = (
            rsa.generate_private_key(public_exponent=65537, key_size=2048)
            .private_bytes(
                encoding=serialization.Encoding.PEM,
                format=serialization.PrivateFormat.PKCS8,
                encryption_algorithm=serialization.NoEncryption(),
            )
            .decode()
        )
        for plugin, credential, settings, scope in (
            ("sentry", {"token": "fake"}, {"organization": "acme"}, {"projects": ["api"]}),
            (
                "github",
                {"app_id": 1, "private_key": key},
                {"owner": "acme", "bot_id": str(bot_id)},
                {"repositories": ["tools"]},
            ),
            (
                "linear",
                {"client_secret": "fake"},
                {"client_id": uuid7().hex, "read_only": False},
                {"teams": ["ENG"]},
            ),
            (
                "google_drive",
                {"client_email": "bot@example.org", "private_key_id": "abcd", "private_key": key},
                {"read_only": False},
                {"drives": ["shared"]},
            ),
        ):
            name = "test-" + uuid7().hex
            created = await client.post(
                "/connections",
                json={"plugin": plugin, "name": name, "credential": credential, "settings": settings},
            )
            self.assertEqual(created.status_code, 201, created.text)
            assigned = await client.put(
                f"/bots/geppetto/connections/{plugin}",
                json={"connection": name, "settings": scope},
            )
            self.assertEqual(assigned.status_code, 200, assigned.text)

        for tool in ("github_add_issue_comment", "comment_on_linear_issue", "create_google_doc"):
            granted = await client.put(f"/bots/geppetto/permissions/{tool}", json={"decision": "allow"})
            self.assertEqual(granted.status_code, 204, granted.text)

    async def _run_graph(self, client: httpx2.AsyncClient, tanuki: TanukiContext, bot_id: UUID) -> None:
        workspace = (await client.get("/plugins/workflows/capabilities")).json()
        policy = workspace["workflow_code"]
        for name in ("linear", "github", "google_drive"):
            self.assertTrue(workspace["actions"][name]["returns_result"])
        steps = [
            {"kind": "trigger", "id": "trigger"},
            {
                "kind": "agent",
                "id": "agent",
                "inputs": ["trigger"],
                "instruction": "Write",
                "bot_id": str(bot_id),
            },
            {"kind": "code", "id": "format", "inputs": ["agent"], "source": FORMAT, "policy": policy},
            {
                "kind": "output",
                "id": "document",
                "inputs": ["format"],
                "delivery": "plugin",
                "plugin": "google_drive",
                "title": "Report",
                "target": "https://drive.google.com/drive/folders/inbox",
            },
            {
                "kind": "output",
                "id": "github",
                "inputs": ["document"],
                "delivery": "plugin",
                "plugin": "github",
                "target": PULL_REQUEST,
            },
            {
                "kind": "output",
                "id": "linear",
                "inputs": ["document"],
                "delivery": "plugin",
                "plugin": "linear",
                "target": "ENG-12",
            },
            {
                "kind": "code",
                "id": "join",
                "inputs": ["linear", "github", "document"],
                "source": JOIN,
                "policy": policy,
            },
            {"kind": "output", "id": "done", "inputs": ["join"], "delivery": "notification"},
        ]
        draft = {
            "title": "Report",
            "graph": {"steps": [dict(step, x=0, y=0) for step in steps]},
            "subscription": {
                "event_type": ScheduleTriggered.type,
                "instruction": "Write",
                "delivery": "none",
                "filter": {"conditions": [{"field": "cron", "operator": "equals", "value": "0 8 * * *"}]},
            },
        }
        for node, change, expected in (
            ("document", {"target": "https://example.org/folders/inbox"}, 400),
            ("linear", {"target": "FIN-12"}, 400),
            ("github", {"target": "acme/private#42"}, 400),
            ("github", {"target": "other/tools#42"}, 400),
            ("format", {"policy": {**policy, "network": not policy["network"]}}, 400),
            ("format", {"inputs": ["join"]}, 422),
            ("join", {"inputs": ["document", "document"]}, 422),
        ):
            with self.subTest(node=node, change=change):
                altered = [step | change if step["id"] == node else step for step in draft["graph"]["steps"]]
                rejected = await client.post(WORKFLOWS, json={**draft, "graph": {"steps": altered}})
                self.assertEqual(rejected.status_code, expected, rejected.text)

        created = await client.post(WORKFLOWS, json=draft)
        self.assertEqual(created.status_code, 201, created.text)
        identifier = UUID(created.json()["subscription"]["id"])
        result = await self._run_until(
            client=client,
            tanuki=tanuki,
            identifier=identifier,
            step_id="done",
            outcome=NotificationDelivered,
        )
        removed = await client.delete("/bots/geppetto/connections/google_drive")
        self.assertEqual(removed.status_code, 204, removed.text)
        blocked = await self._run_until(
            client=client, tanuki=tanuki, identifier=identifier, step_id="document", outcome=StepBlocked
        )
        await DBOS.get_result_async(workflow_id=f"{blocked.id}:maintenance.report_blocked")
        await DBOS.get_result_async(workflow_id=f"{blocked.run_id}:maintenance.watch_manual")
        failure = await self._failure(
            tanuki=tanuki, identifier=identifier, occurrence=str(blocked.run_id), notified=False
        )
        async with tanuki.session_factory() as db:
            deadline = await tanuki.event_store.find_event(
                db=db, key=f"{RunCheckRequested.type}:{identifier}:{blocked.run_id}"
            )
        self.assertIsInstance(deadline, RunCheckRequested)
        self.assertIn("blocked", failure.incident.failure)

        self.assertEqual(result.text, f"{ISSUE}#comment {PULL_REQUEST}#comment {DOCUMENT}")
        self.assertEqual(self.comments, [DOCUMENT, DOCUMENT])
        self.assertEqual(len(self.documents), 1)
        for part in (b"text/markdown", b"# Draft", b"Report", b"inbox"):
            self.assertIn(part, self.documents[0])

    async def _run_until[Outcome: Event](
        self,
        *,
        client: httpx2.AsyncClient,
        tanuki: TanukiContext,
        identifier: UUID,
        step_id: str,
        outcome: type[Outcome],
    ) -> Outcome:
        run = await client.post(f"/plugins/schedules/bots/geppetto/{identifier}/runs")
        self.assertEqual(run.status_code, 202, run.text)
        step = WorkflowStepRun(workflow_id=identifier, run_id=UUID(run.json()["event_id"]), step_id=step_id)
        while True:
            async with tanuki.session_factory() as db:
                result = await tanuki.event_store.find_event(db=db, key=step.key(event_type=outcome.type))
                if isinstance(result, outcome):
                    return result
            await asyncio.sleep(0.1)
