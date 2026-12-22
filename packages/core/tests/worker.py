import asyncio
import logging
import os
import sys
from collections.abc import AsyncGenerator
from contextlib import asynccontextmanager
from functools import partial
from http import HTTPStatus
from itertools import count
from typing import ClassVar, override
from uuid import UUID, uuid7

import anyio
import httpx2
from dbos import DBOS
from pydantic import SecretStr
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.app import Tanuki
from tanuki.lib.context import PluginContext, TanukiContext
from tanuki.lib.dependencies import get_bot_conversation
from tanuki.lib.engine.events import EventSink
from tanuki.lib.engine.injection import inject
from tanuki.lib.settings import TanukiSettings
from tanuki.plugin.turn import PluginTurn
from tanuki.plugins.harnesses.remote.plugin import RemoteHarness
from tanuki.plugins.harnesses.remote.schema import RuntimePool
from tanuki.queries import bot as bots
from tanuki.queries import control
from tanuki.queries import event as records
from tanuki.queries import user as users
from tanuki.schema.base import Schema
from tanuki.schema.bot import BotMessageCreate
from tanuki.schema.control import ControlUpdate
from tanuki.schema.events.base import Event
from tanuki.schema.events.bot import BotTurnRequested
from tanuki.schema.events.tanuki import HookFailed
from tanuki.schema.permission import Decision, PluginGrant
from tanuki.tools.base import Tool, ToolContext, tool
from tanuki_protocol.runtime import CALL_ID_META, Assignment, Registration, RuntimeEvent
from tanuki_protocol.turns import HarnessResult, TurnUsage

CRASH = 80


class Receipt(Schema):
    operation_id: UUID


class Written(Event):
    type: ClassVar[str] = "test.record.written"
    operation_id: UUID


class Writer(Tool):
    def __init__(self, folder: anyio.Path, phase: str) -> None:
        self.folder = folder
        self.phase = phase

    @tool("Record a write")
    async def record_write(self, context: ToolContext) -> Receipt:
        if context.operation_id is None:
            raise AssertionError

        async with await anyio.open_file(self.folder / "writes", "a") as stream:
            await stream.write(f"{context.operation_id}\n")

        if self.phase == "during":
            os._exit(CRASH)

        await context.events.emit(
            event=Written(operation_id=context.operation_id, key=str(context.operation_id))
        )
        return Receipt(operation_id=context.operation_id)


class Provider(RemoteHarness):
    permissions = Writer.permissions
    events: ClassVar[tuple[type[Event], ...]] = (Written,)

    def __init__(self, folder: anyio.Path, phase: str) -> None:
        super().__init__(name="test", pool=RuntimePool(token=SecretStr(uuid7().hex), models=("local",)))
        self.folder = folder
        self.phase = phase

    @asynccontextmanager
    @override
    async def lifespan(self, tanuki: PluginContext) -> AsyncGenerator[None]:
        async with (
            httpx2.AsyncClient(
                transport=httpx2.ASGITransport(app=self.started.app),
                base_url=f"http://test/plugins/{self.name}/",
            ) as client,
            asyncio.TaskGroup() as group,
        ):
            worker = group.create_task(self.serve_assignments(client=client))
            try:
                yield
            finally:
                worker.cancel()

    async def serve_assignments(self, client: httpx2.AsyncClient) -> None:
        registration = Registration(
            version=4,
            worker=uuid7(),
            runtime=self.name,
            harness=self.worker_harness,
            models=frozenset({"local"}),
        )
        while True:
            response = await client.post(
                "claim",
                headers={"Authorization": f"Bearer {self.pools[0].token.get_secret_value()}"},
                json=registration.model_dump(mode="json"),
            )
            if response.status_code == HTTPStatus.NO_CONTENT:
                continue
            assignment = Assignment.model_validate_json(response.raise_for_status().content)
            client.headers["Authorization"] = f"Bearer {assignment.lease}"
            await self.run_assignment(assignment=assignment, client=client)

    async def run_assignment(self, assignment: Assignment, client: httpx2.AsyncClient) -> None:
        post = partial(self.post, assignment=assignment, client=client)
        sequence = count(start=1)
        await post(event=RuntimeEvent(sequence=next(sequence), kind="started"))
        if not assignment.isolated:
            await post(event=RuntimeEvent(sequence=next(sequence), kind="steer"))
        checkpoint = RuntimeEvent(sequence=next(sequence), kind="checkpoint", checkpoint="answered")
        if assignment.resume is None:
            async with await anyio.open_file(self.folder / "models", "a") as stream:
                await stream.write("request\n")
        await post(event=checkpoint)

        output = await self.respond(assignment=assignment, client=client)
        if output is None:
            await post(event=RuntimeEvent(sequence=next(sequence), kind="interrupted"))
            return

        usage = TurnUsage(
            requests=1,
            input_tokens=0,
            output_tokens=0,
            cache_read_tokens=0,
            cache_write_tokens=0,
            cost_usd=None,
        )
        result = HarnessResult(output=output, usage=usage)
        await post(event=RuntimeEvent(sequence=next(sequence), kind="completed", result=result))

    async def post(self, assignment: Assignment, client: httpx2.AsyncClient, event: RuntimeEvent) -> None:
        response = await client.post(f"{assignment.execution}/events", json=event.model_dump(mode="json"))
        response.raise_for_status()

    async def respond(self, assignment: Assignment, client: httpx2.AsyncClient) -> str | None:
        await self.call(assignment=assignment, client=client, name="record_write")
        if self.phase == "between":
            os._exit(CRASH)
        if self.phase == "interrupted" and assignment.resume is None:
            return None
        await self.call(assignment=assignment, client=client, name="list_subscriptions")
        return "done"

    async def call(self, assignment: Assignment, client: httpx2.AsyncClient, name: str) -> None:
        response = await client.post(
            f"{assignment.execution}/mcp",
            json={
                "jsonrpc": "2.0",
                "id": str(uuid7()),
                "method": "tools/call",
                "params": {"name": name, "arguments": {}, "_meta": {CALL_ID_META: name}},
            },
        )
        reply = response.raise_for_status().json()
        if "error" in reply or reply["result"]["isError"]:
            raise AssertionError(reply)

    @asynccontextmanager
    @override
    async def turn(self, db: AsyncSession, context: ToolContext) -> AsyncGenerator[PluginTurn]:
        yield PluginTurn(tools=[Writer(folder=self.folder, phase=self.phase)])
        if self.phase == "after":
            os._exit(CRASH)


async def submit(tanuki: TanukiContext, folder: anyio.Path) -> None:
    async with tanuki.session_factory() as db:
        started = await tanuki.event_store.find_event(db=db, key=f"tanuki.started:{tanuki.version}")
        if started is None:
            raise AssertionError
        await DBOS.get_result_async(workflow_id=f"{started.id}:bots.sync_builtins")
        bot = await bots.get_bot(db=db, name="geppetto")
        if await control.find_control(db=db, bot_id=bot.id) is None:
            await control.update_control(
                db=db,
                bot_id=bot.id,
                policy=ControlUpdate(
                    tool_grants=[PluginGrant(plugin="test", tool="record_write", decision=Decision.ALLOW)]
                ),
            )
        email = f"{uuid7()}@example.org"
        await users.create_user(db=db, email=email)
        user = await users.get_user_by_email(db=db, email=email)
        events = EventSink(db=db, store=tanuki.event_store)
        async with inject(provider=get_bot_conversation, tanuki=tanuki, events=events) as service:
            message = await service.send_message(bot=bot, message=BotMessageCreate(text="write"), user=user)
            reply = await service.send_message(
                bot=bot, message=BotMessageCreate(text="follow-up", session_id=message.session_id), user=user
            )
            await (folder / "message").write_text(f"{message.message_id}\n{email}\n{reply.message_id}")
        await db.commit()


async def run(folder: anyio.Path, phase: str) -> None:
    application = Tanuki(
        settings=TanukiSettings(
            database_url=os.environ["TANUKI_CHECK_DATABASE_URL"],
            version=uuid7().hex,
            default_model_id="test:local",
        )
    )
    provider = Provider(folder=folder, phase=phase)
    application.register(plugin=provider)
    app = application.api()

    async with app.router.lifespan_context(app):
        tanuki = provider.started
        if phase != "resume":
            await submit(tanuki=tanuki, folder=folder)
        if phase not in {"resume", "interrupted"}:
            await asyncio.Event().wait()
            return

        message_id, email, reply_id = (await (folder / "message").read_text()).splitlines()
        async with tanuki.session_factory() as db:
            request = await records.find_turn_outcome(
                db=db, origin_event_id=UUID(message_id), event_types=[BotTurnRequested.type]
            )
            if request is None:
                raise AssertionError

            turn = f"{request.id}:turns.run_turn"
            await DBOS.get_result_async(workflow_id=turn)
            failure = await tanuki.event_store.find_event(db=db, key=f"{HookFailed.type}:{turn}")
            if failure is not None:
                await DBOS.get_result_async(workflow_id=f"{failure.id}:turns.report_failed_turn")
            events = EventSink(db=db, store=tanuki.event_store)
            async with inject(provider=get_bot_conversation, tanuki=tanuki, events=events) as service:
                detail = await service.read_message(
                    bot=await bots.get_bot(db=db, name="geppetto"),
                    message_id=UUID(message_id),
                    user=await users.get_user_by_email(db=db, email=email),
                )
                reply = await service.read_message(
                    bot=await bots.get_bot(db=db, name="geppetto"),
                    message_id=UUID(reply_id),
                    user=await users.get_user_by_email(db=db, email=email),
                )
            if reply.answered_by != detail.message_id or reply.status != detail.status:
                raise AssertionError(reply)
            await (folder / "status").write_text(detail.status)
            operation = (await (folder / "writes").read_text()).splitlines()[0]
            written = await tanuki.event_store.find_event(db=db, key=operation)
            await (folder / "recorded").write_text(str(isinstance(written, Written)))


if __name__ == "__main__":
    logging.disable(logging.CRITICAL)
    asyncio.run(run(folder=anyio.Path(sys.argv[1]), phase=sys.argv[2]))
