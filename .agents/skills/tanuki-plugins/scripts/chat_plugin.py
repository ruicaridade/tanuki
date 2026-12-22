import asyncio
from collections.abc import AsyncGenerator
from contextlib import asynccontextmanager
from typing import ClassVar, override
from uuid import UUID, uuid7

from fastapi import Request, Response, status
from rehearsal import rehearse
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.plugin import (
    Bot,
    BotNoticeRequested,
    BotTurnCompleted,
    BotTurnSkipped,
    Conversational,
    Event,
    EventSource,
    HarnessTurn,
    HookContext,
    Ingress,
    Observer,
    ReplyChannel,
    ReplyProtocol,
    Schema,
    SubscriptionCreate,
    SubscriptionFilter,
    TurnInitiator,
    TurnInput,
    TurnSource,
    VerifiedIdentity,
    private_memory_actor,
    read_body,
)

NAME = "pager"


class PagerMessage(Schema):
    message_id: str
    room: str
    email: str
    text: str


class PagerMessageReceived(Conversational):
    type: ClassVar[str] = "pager.message.received"

    room: str
    email: str
    text: str

    @property
    @override
    def conversation_key(self) -> str:
        return f"{NAME}:{self.room}"

    @property
    @override
    def actor_id(self) -> str:
        return f"{NAME}-{self.email}"

    @property
    @override
    def memory_actor_id(self) -> str:
        return private_memory_actor(NAME, self.room)

    @property
    @override
    def author_bot_id(self) -> UUID | None:
        return None


class PagerReplies(ReplyProtocol[PagerMessageReceived]):
    def __init__(self, sent: list[tuple[str, str]]) -> None:
        self.sent = sent

    @override
    async def post_reply(self, turn: BotTurnCompleted, origin: PagerMessageReceived) -> None:
        if not turn.silent:
            self.sent.append((origin.room, turn.text))

    @override
    async def post_notice(self, notice: BotNoticeRequested, origin: PagerMessageReceived) -> None:
        self.sent.append((origin.room, notice.text))

    @override
    async def mark_hop_limit(self, turn: BotTurnSkipped, origin: PagerMessageReceived) -> None:
        self.sent.append((origin.room, "I stopped, because bots kept answering each other."))

    @override
    async def refuse_access(self, turn: BotTurnSkipped, origin: PagerMessageReceived) -> bool:
        self.sent.append((origin.room, f"Ask {' or '.join(turn.owner_emails)} for access."))
        return True


class PagerPlugin(EventSource, TurnSource, Observer, ReplyChannel[PagerMessageReceived]):
    name: ClassVar[str] = NAME
    events: ClassVar[tuple[type[Event], ...]] = (PagerMessageReceived,)
    reply_origin = PagerMessageReceived

    def __init__(self, secret: str) -> None:
        self.secret = secret
        self.sent: list[tuple[str, str]] = []

    @override
    async def receive(self, request: Request, db: AsyncSession) -> Ingress:
        if request.headers.get("x-pager-secret") != self.secret:
            return Ingress(response=Response(status_code=status.HTTP_401_UNAUTHORIZED), events=[])

        message = PagerMessage.model_validate_json(await read_body(request=request, limit=65536))
        received = PagerMessageReceived(
            key=f"{PagerMessageReceived.type}:{message.message_id}",
            room=message.room,
            email=message.email,
            text=message.text,
        )
        return Ingress(response=Response(status_code=status.HTTP_200_OK), events=[received])

    @override
    async def compose_turn(self, db: AsyncSession, event: Event, bot: Bot) -> TurnInput | None:
        return (
            TurnInput(context=f"Pager room {event.room}", text=event.text)
            if isinstance(event, PagerMessageReceived)
            else None
        )

    @override
    async def initiator(self, db: AsyncSession, event: Event) -> TurnInitiator | None:
        return (
            TurnInitiator(
                identity=VerifiedIdentity(plugin=self.name, external_id=event.email, email=event.email)
            )
            if isinstance(event, PagerMessageReceived)
            else None
        )

    @override
    async def can_observe(self, db: AsyncSession, bot: Bot, draft: SubscriptionCreate) -> str | None:
        return None

    @asynccontextmanager
    @override
    async def replies(self, context: HookContext) -> AsyncGenerator[PagerReplies]:
        yield PagerReplies(sent=self.sent)


async def answer(turn: HarnessTurn) -> str:
    if turn.text == "Fail":
        raise RuntimeError(turn.text)

    return f"You said: {turn.text}"


async def main() -> None:
    pager = PagerPlugin(secret="secret")

    async with rehearse(plugins=[pager], answer=answer) as rehearsal:
        bot = await rehearsal.add_bot(name=f"pager_{uuid7().hex[-8:]}")
        await rehearsal.subscribe(
            bot=bot,
            draft=SubscriptionCreate(
                event_type=PagerMessageReceived.type, filter=SubscriptionFilter(conditions=[])
            ),
        )

        for room, email, text in (
            ("answered", "admin@example.org", "Hello"),
            ("failed", "admin@example.org", "Fail"),
            ("refused", "stranger@example.org", "Hello"),
        ):
            message = PagerMessage(message_id=uuid7().hex, room=room, email=email, text=text)
            response = await rehearsal.http.post(
                f"/events/{NAME}", content=message.model_dump_json(), headers={"x-pager-secret": "secret"}
            )
            response.raise_for_status()

        for event in await rehearsal.settle():
            print(event.type)

        print(*pager.sent, sep="\n")


if __name__ == "__main__":
    asyncio.run(main())
