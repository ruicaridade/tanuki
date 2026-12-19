import asyncio
import logging
import os
import sys
from collections.abc import AsyncGenerator
from contextlib import asynccontextmanager
from typing import ClassVar, override
from uuid import UUID, uuid7

import anyio
from dbos import DBOS
from pydantic_ai import ModelMessage, ModelResponse, TextPart, ToolCallPart, ToolReturnPart
from pydantic_ai.models.function import AgentInfo, FunctionModel
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.app import Tanuki
from tanuki.lib.dependencies import get_bot_conversation
from tanuki.lib.events import EventSink
from tanuki.lib.injection import inject
from tanuki.lib.models import ModelChoice
from tanuki.lib.plugin import PluginTurn
from tanuki.lib.runtime import TanukiRuntime
from tanuki.lib.settings import TanukiSettings
from tanuki.plugins.harnesses.pydantic_ai.model import BotModel
from tanuki.plugins.harnesses.pydantic_ai.plugin import PydanticAIModelPlugin
from tanuki.queries import bot as bots
from tanuki.queries import event as records
from tanuki.queries import user as users
from tanuki.schema.base import Schema
from tanuki.schema.bot import BotMessageCreate, BotThinking
from tanuki.schema.events.base import Event
from tanuki.schema.events.bot import BotTurnRequested
from tanuki.tools.base import Tool, ToolContext, tool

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


class Provider(PydanticAIModelPlugin):
    name: ClassVar[str] = "test"
    events: ClassVar[tuple[type[Event], ...]] = (Written,)

    def __init__(self, folder: anyio.Path, phase: str) -> None:
        self.folder = folder
        self.phase = phase

    @override
    def models(self) -> list[ModelChoice]:
        return [ModelChoice(model_id="local", name="Local", summary="", best_for="", alternatives=())]

    @override
    def model(self, model_id: str, thinking: BotThinking) -> BotModel:
        return BotModel(model=FunctionModel(function=self.respond), settings={})

    async def respond(self, messages: list[ModelMessage], _info: AgentInfo) -> ModelResponse:
        if not any(isinstance(part, ToolReturnPart) for part in messages[-1].parts):
            async with await anyio.open_file(self.folder / "models", "a") as stream:
                await stream.write("request\n")
            return ModelResponse(
                parts=[
                    ToolCallPart(tool_name="record_write", args={}, tool_call_id="write"),
                    ToolCallPart(tool_name="list_subscriptions", args={}, tool_call_id="subscriptions"),
                ]
            )

        if self.phase == "after":
            os._exit(CRASH)

        return ModelResponse(parts=[TextPart(content="done")])

    @asynccontextmanager
    @override
    async def turn(self, db: AsyncSession, context: ToolContext) -> AsyncGenerator[PluginTurn]:
        yield PluginTurn(tools=[Writer(folder=self.folder, phase=self.phase)])


async def submit(runtime: TanukiRuntime, folder: anyio.Path) -> None:
    async with runtime.session_factory() as db:
        started = await runtime.event_store.find_event(db=db, key=f"tanuki.started:{runtime.version}")
        if started is None:
            raise AssertionError
        await DBOS.get_result_async(workflow_id=f"{started.id}:bots.sync_builtins")
        bot = await bots.get_bot(db=db, name="geppetto")
        email = f"{uuid7()}@example.org"
        await users.create_user(db=db, email=email)
        user = await users.get_user_by_email(db=db, email=email)
        events = EventSink(db=db, store=runtime.event_store)
        async with inject(provider=get_bot_conversation, runtime=runtime, events=events) as service:
            message = await service.send_message(bot=bot, message=BotMessageCreate(text="write"), user=user)
            reply = await service.send_message(
                bot=bot, message=BotMessageCreate(text="follow-up", session_id=message.session_id), user=user
            )
            await (folder / "message").write_text(f"{message.message_id}\n{email}\n{reply.message_id}")
        await db.commit()


async def run(folder: anyio.Path, phase: str) -> None:
    tanuki = Tanuki(
        settings=TanukiSettings(
            database_url=os.environ["TANUKI_CHECK_DATABASE_URL"],
            version=uuid7().hex,
            default_model_id="test:local",
        )
    )
    provider = Provider(folder=folder, phase=phase)
    tanuki.register(plugin=provider)
    app = tanuki.api()

    async with app.router.lifespan_context(app):
        runtime = provider.runtime
        if phase != "resume":
            await submit(runtime=runtime, folder=folder)
            await asyncio.Event().wait()
            return

        message_id, email, reply_id = (await (folder / "message").read_text()).splitlines()
        async with runtime.session_factory() as db:
            request = await records.find_turn_outcome(
                db=db, origin_event_id=UUID(message_id), event_types=[BotTurnRequested.type]
            )
            if request is None:
                raise AssertionError

            await DBOS.get_result_async(workflow_id=f"{request.id}:turns.run_turn")
            events = EventSink(db=db, store=runtime.event_store)
            async with inject(provider=get_bot_conversation, runtime=runtime, events=events) as service:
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
            written = await runtime.event_store.find_event(db=db, key=operation)
            await (folder / "recorded").write_text(str(isinstance(written, Written)))


if __name__ == "__main__":
    logging.disable(logging.CRITICAL)
    asyncio.run(run(folder=anyio.Path(sys.argv[1]), phase=sys.argv[2]))
