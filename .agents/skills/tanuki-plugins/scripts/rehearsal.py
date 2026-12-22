import asyncio
import logging
from collections.abc import AsyncGenerator, Awaitable, Callable, Sequence
from contextlib import asynccontextmanager
from dataclasses import dataclass
from datetime import timedelta
from typing import ClassVar, override
from uuid import UUID, uuid7

import httpx2
from fastapi import Request
from pydantic import SecretStr
from sqlalchemy import exists, select
from starlette.types import Receive, Scope, Send

from tanuki.app import Tanuki
from tanuki.lib.context import TanukiContext
from tanuki.lib.engine import execution
from tanuki.lib.engine.events import EventSink
from tanuki.lib.settings import TanukiSettings
from tanuki.models.event import EventRecord, PendingHook
from tanuki.plugin import (
    Bot,
    Event,
    HarnessResult,
    HarnessTurn,
    IdentitySource,
    ModelChoice,
    Plugin,
    RuntimePlugin,
    SubscriptionCreate,
    SubscriptionDep,
    TurnUsage,
    VerifiedIdentity,
    replies,
)
from tanuki.queries.bot import find_bot

ADMIN = "admin@example.org"
QUICK = timedelta(milliseconds=100)
SETTLE_LIMIT = 15

type Answer = Callable[[HarnessTurn], Awaitable[str]]


class ScriptedRuntime(RuntimePlugin):
    name: ClassVar[str] = "scripted"

    def __init__(self, answer: Answer) -> None:
        self.answer = answer

    @override
    def models(self) -> Sequence[ModelChoice]:
        return [ModelChoice(model_id="model", name="Scripted", summary="", best_for="", alternatives=())]

    @override
    async def dispatch(self, turn: HarnessTurn) -> HarnessResult:
        usage = TurnUsage(
            requests=1,
            input_tokens=0,
            output_tokens=0,
            cache_read_tokens=0,
            cache_write_tokens=0,
            cost_usd=None,
        )
        return HarnessResult(output=await self.answer(turn), usage=usage)


class HeaderIdentity(IdentitySource):
    name: ClassVar[str] = "header_identity"

    @override
    async def identify(self, request: Request) -> VerifiedIdentity | None:
        email = request.headers.get("x-email")
        return None if email is None else VerifiedIdentity(plugin=self.name, external_id=email, email=email)


async def get_subscription_service(subscriptions: SubscriptionDep) -> SubscriptionDep:
    return subscriptions


@dataclass(frozen=True)
class Rehearsal:
    tanuki: TanukiContext
    http: httpx2.AsyncClient
    runtime: ScriptedRuntime
    started_at: UUID

    async def add_bot(self, name: str) -> Bot:
        draft = {"name": name, "display_name": name, "description": "Rehearses a plugin", "soul": "Be brief."}
        response = await self.http.post("/bots", json=draft)
        response.raise_for_status()

        async with self.tanuki.session_factory() as db:
            bot = await find_bot(db=db, name=name)

        if bot is None:
            raise LookupError(name)

        return bot

    async def subscribe(self, bot: Bot, draft: SubscriptionCreate) -> None:
        async with self.tanuki.session_factory() as db:
            events = EventSink(db=db, store=self.tanuki.event_store)

            async with self.runtime.inject(provider=get_subscription_service, events=events) as subscriptions:
                await subscriptions.subscribe(
                    bot=bot, draft=draft, created_by="rehearsal", created_by_user_id=None
                )

            await db.commit()

    async def emit(self, event: Event) -> None:
        async with self.tanuki.session_factory() as db:
            await EventSink(db=db, store=self.tanuki.event_store).emit(event=event)
            await db.commit()

    async def settle(self) -> list[EventRecord]:
        running = select(
            exists().where(PendingHook.event_id > self.started_at, PendingHook.failure_id.is_(None))
        )

        for _ in range(SETTLE_LIMIT * 10):
            await asyncio.sleep(0.1)

            async with self.tanuki.session_factory() as db:
                if (await db.scalar(running)) is False:
                    break

        async with self.tanuki.session_factory() as db:
            return list(
                await db.scalars(
                    select(EventRecord).where(EventRecord.id > self.started_at).order_by(EventRecord.id)
                )
            )


async def echo(turn: HarnessTurn) -> str:
    return f"You said: {turn.text}"


@asynccontextmanager
async def rehearse(plugins: Sequence[Plugin], answer: Answer = echo) -> AsyncGenerator[Rehearsal]:
    logging.getLogger("dbos").setLevel(logging.WARNING)
    execution.RETRY_DELAYS = (QUICK, QUICK, QUICK)
    replies.REPORT_DELAY = QUICK
    replies.NOTICE_DELAYS = (QUICK, QUICK, QUICK, QUICK)
    runtime = ScriptedRuntime(answer=answer)
    settings = TanukiSettings(
        version=f"rehearsal-{uuid7().hex}",
        default_model_id="scripted:model",
        admin_emails=(ADMIN,),
        secret_key=SecretStr("rehearsal"),
    )
    tanuki = Tanuki(settings=settings, plugins=())

    for plugin in (HeaderIdentity(), runtime, *plugins):
        tanuki.register(plugin=plugin)

    app = tanuki.api()

    async with app.router.lifespan_context(app) as state:

        async def serve(scope: Scope, receive: Receive, send: Send) -> None:
            await app({**scope, "state": {**(state or {})}}, receive, send)

        transport = httpx2.ASGITransport(app=serve)

        async with httpx2.AsyncClient(
            transport=transport, base_url="http://tanuki", headers={"x-email": ADMIN}
        ) as http:
            yield Rehearsal(tanuki=runtime.started, http=http, runtime=runtime, started_at=uuid7())
