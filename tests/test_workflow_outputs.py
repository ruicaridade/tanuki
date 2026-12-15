import asyncio
import json
import os
import tempfile
from pathlib import Path
from typing import override
from unittest import IsolatedAsyncioTestCase
from uuid import UUID, uuid7

import anyio
import httpx2
from cryptography.hazmat.primitives import serialization
from cryptography.hazmat.primitives.asymmetric import rsa
from dbos import DBOS
from pydantic import SecretStr
from pydantic_ai import ModelMessage, ModelResponse, TextPart
from pydantic_ai.models.function import AgentInfo
from pydantic_ai.workspaces import LocalWorkspaceBackend, WorkspaceBackend

from tanuki.app import Tanuki
from tanuki.lib.dependencies import get_optional_user
from tanuki.lib.plugin import SandboxPlugin
from tanuki.lib.runtime import TanukiRuntime
from tanuki.lib.settings import TanukiSettings
from tanuki.lib.state import get_runtime
from tanuki.plugins.dashboard.events import NotificationDelivered, StepBlocked
from tanuki.plugins.dashboard.plugin import DashboardPlugin
from tanuki.plugins.github.plugin import GithubPlugin
from tanuki.plugins.github.settings import GithubSettings
from tanuki.plugins.google_drive.plugin import GoogleDrivePlugin
from tanuki.plugins.linear.plugin import LinearPlugin
from tanuki.plugins.schedules.events import ScheduleTriggered
from tanuki.plugins.schedules.plugin import SchedulesPlugin
from tanuki.queries import bot as bots
from tanuki.queries import user as users
from tanuki.schema.events.base import Event
from tanuki.schema.workflow import WorkflowCodePolicy, WorkflowStepRun
from tests.worker import Provider

DOCUMENT = "https://docs.google.com/document/d/doc/edit"
PULL_REQUEST = "https://github.com/acme/tools/pull/42"
ISSUE = "https://linear.app/acme/issue/ENG-12"
DASHBOARD = "/plugins/dashboard"
WORKFLOWS = f"{DASHBOARD}/bots/geppetto/workflows"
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


class Model(Provider):
    @override
    async def respond(self, messages: list[ModelMessage], _info: AgentInfo) -> ModelResponse:
        return ModelResponse(parts=[TextPart(content="Draft")])


class LocalSandbox(SandboxPlugin):
    name = "local"
    workflow_code = WorkflowCodePolicy(isolation="local", network=True)

    def __init__(self, folder: anyio.Path) -> None:
        self.folder = folder

    @override
    async def attach(self, workspace_id: str | None) -> WorkspaceBackend:
        directory = self.folder / uuid7().hex
        await directory.mkdir()
        return LocalWorkspaceBackend(working_dir=Path(directory))

    @override
    def workspace_id(self, backend: WorkspaceBackend) -> str | None:
        return None

    @override
    def facts(self) -> list[str]:
        return []


class WorkflowOutputs(IsolatedAsyncioTestCase):
    async def _respond(self, request: httpx2.Request) -> httpx2.Response:
        path = request.url.path
        if path.endswith("/token"):
            return httpx2.Response(200, json={"access_token": "fake", "expires_in": 7200})
        if request.url.host == "api.github.com":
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
        if path == "/repos/acme/tools/issues/42/comments":
            self.comments.append(json.loads(request.content)["body"])
            return httpx2.Response(201, json={"id": 123, "html_url": PULL_REQUEST + "#comment"})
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
            if request.method != "POST":
                return httpx2.Response(405)
            message = json.loads(request.content)
            if "id" not in message:
                return httpx2.Response(202)
            result = (
                {
                    "protocolVersion": message["params"]["protocolVersion"],
                    "capabilities": {"tools": {}},
                    "serverInfo": {"name": "test", "version": "1"},
                }
                if message["method"] == "initialize"
                else {"tools": []}
            )
            return httpx2.Response(200, json={"jsonrpc": "2.0", "id": message["id"], "result": result})
        raise AssertionError(path)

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
        tanuki = Tanuki(settings=settings)
        transport = httpx2.MockTransport(self._respond)
        dashboard = DashboardPlugin()
        with tempfile.TemporaryDirectory() as directory:
            folder = anyio.Path(directory)
            tanuki.register(plugin=Model(folder=folder, phase="normal"))
            tanuki.register(plugin=LocalSandbox(folder=folder))
            tanuki.register(plugin=SchedulesPlugin())
            tanuki.register(plugin=GithubPlugin(settings=GithubSettings(mcp_url=None), transport=transport))
            tanuki.register(plugin=LinearPlugin(transport=transport))
            tanuki.register(plugin=GoogleDrivePlugin(transport=transport))
            tanuki.register(plugin=dashboard)
            app = tanuki.api()
            async with asyncio.timeout(90), app.router.lifespan_context(app):
                runtime = dashboard.runtime
                app.dependency_overrides[get_runtime] = lambda: runtime
                async with runtime.session_factory() as db:
                    started = await runtime.event_store.find_event(
                        db=db, key=f"tanuki.started:{runtime.version}"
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
                    await self._run_graph(client=client, runtime=runtime, bot_id=bot.id)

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
                f"{DASHBOARD}/connections",
                json={"plugin": plugin, "name": name, "credential": credential, "settings": settings},
            )
            self.assertEqual(created.status_code, 201, created.text)
            assigned = await client.put(
                f"{DASHBOARD}/bots/geppetto/connections/{plugin}",
                json={"connection": name, "settings": scope},
            )
            self.assertEqual(assigned.status_code, 200, assigned.text)

    async def _run_graph(self, client: httpx2.AsyncClient, runtime: TanukiRuntime, bot_id: UUID) -> None:
        workspace = (await client.get(f"{DASHBOARD}/workspace")).json()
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
            runtime=runtime,
            identifier=identifier,
            step_id="done",
            outcome=NotificationDelivered,
        )
        removed = await client.delete(f"{DASHBOARD}/bots/geppetto/connections/google_drive")
        self.assertEqual(removed.status_code, 204, removed.text)
        await self._run_until(
            client=client, runtime=runtime, identifier=identifier, step_id="document", outcome=StepBlocked
        )

        self.assertEqual(result.text, f"{ISSUE}#comment {PULL_REQUEST}#comment {DOCUMENT}")
        self.assertEqual(self.comments, [DOCUMENT, DOCUMENT])
        self.assertEqual(len(self.documents), 1)
        for part in (b"text/markdown", b"# Draft", b"Report", b"inbox"):
            self.assertIn(part, self.documents[0])

    async def _run_until[Outcome: Event](
        self,
        *,
        client: httpx2.AsyncClient,
        runtime: TanukiRuntime,
        identifier: UUID,
        step_id: str,
        outcome: type[Outcome],
    ) -> Outcome:
        run = await client.post(f"/plugins/schedules/bots/geppetto/{identifier}/runs")
        self.assertEqual(run.status_code, 202, run.text)
        step = WorkflowStepRun(workflow_id=identifier, run_id=UUID(run.json()["event_id"]), step_id=step_id)
        while True:
            async with runtime.session_factory() as db:
                result = await runtime.event_store.find_event(db=db, key=step.key(event_type=outcome.type))
                if isinstance(result, outcome):
                    return result
            await asyncio.sleep(0.1)
