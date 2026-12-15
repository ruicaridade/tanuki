from collections.abc import Sequence
from contextlib import aclosing
from typing import override
from uuid import UUID

from pydantic_ai.messages import (
    BinaryContent,
    ModelMessage,
    ModelRequest,
    ModelResponse,
    TextPart,
    ToolCallPart,
    ToolReturnPart,
    UserPromptPart,
)
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.memory import PUBLIC_MEMORY_ACTOR
from tanuki.models.bot import Bot
from tanuki.plugins.memory import queries
from tanuki.plugins.memory.errors import ConversationNotFoundError
from tanuki.plugins.memory.proto import MemoryRecallProtocol, SnapshotReaderProtocol
from tanuki.plugins.memory.schema import (
    ReactionDetail,
    TranscriptExcerpt,
    TranscriptMatch,
    TranscriptMessage,
    TranscriptRole,
)
from tanuki.plugins.memory.snapshot import MemoryQuery, MemoryResult

MAX_TEXT = 200_000


class MemoryService(MemoryRecallProtocol):
    def __init__(
        self, db: AsyncSession, recall_tools: frozenset[str], reader: SnapshotReaderProtocol
    ) -> None:
        self.db = db
        self.recall_tools = recall_tools
        self.reader = reader

    async def record(
        self,
        bot: Bot,
        session_id: str,
        memory_actor_id: str,
        messages: list[ModelMessage],
        reply_to_request_id: UUID | None,
    ) -> None:
        if not messages:
            return
        start = await queries.get_memory_message_count(
            db=self.db, session_id=session_id, bot_id=bot.id, memory_actor_ids=[memory_actor_id]
        )
        await queries.create_memory_messages(
            db=self.db,
            session_id=session_id,
            bot_id=bot.id,
            memory_actor_id=memory_actor_id,
            start=start,
            reply_to_request_id=reply_to_request_id,
            entries=[(*self._render(message=message), message) for message in messages],
        )

    @override
    async def query(self, bot: Bot, memory_actor_id: str, query: MemoryQuery) -> MemoryResult:
        records = queries.list_snapshot_rows(
            db=self.db, bot_id=bot.id, memory_actor_ids=_visible(memory_actor_id=memory_actor_id), query=query
        )
        async with aclosing(records):
            return await self.reader.read(query=query, records=records)

    @override
    async def search(self, bot: Bot, memory_actor_id: str, query: str, limit: int) -> list[TranscriptMatch]:
        rows = await queries.list_memory_matches(
            db=self.db,
            bot_id=bot.id,
            memory_actor_ids=_visible(memory_actor_id=memory_actor_id),
            query=query,
            limit=limit,
        )
        reactions = await self._reactions(message_ids=[row[0] for row in rows])
        return [
            TranscriptMatch(
                conversation_id=session_id,
                position=position,
                role=role,
                occurred_at=occurred_at,
                excerpt=excerpt,
                reactions=reactions.get(message_id, []),
            )
            for message_id, session_id, position, role, occurred_at, excerpt in rows
        ]

    @override
    async def read(
        self, bot: Bot, memory_actor_id: str, session_id: str, start: int, count: int
    ) -> TranscriptExcerpt:
        actors = _visible(memory_actor_id=memory_actor_id)
        total = await queries.get_memory_message_count(
            db=self.db,
            session_id=session_id,
            bot_id=bot.id,
            memory_actor_ids=actors,
        )

        if not total:
            raise ConversationNotFoundError(conversation_id=session_id)

        found = await queries.list_memory_messages(
            db=self.db,
            bot_id=bot.id,
            memory_actor_ids=actors,
            session_id=session_id,
            start=start,
            count=count,
        )
        reactions = await self._reactions(message_ids=[message.id for message in found])
        return TranscriptExcerpt(
            conversation_id=session_id,
            total=total,
            lines=[
                TranscriptMessage(
                    position=message.position,
                    role=message.role,
                    occurred_at=message.created_at,
                    text=message.text,
                    reactions=reactions.get(message.id, []),
                )
                for message in found
            ],
        )

    async def _reactions(self, message_ids: Sequence[UUID]) -> dict[UUID, list[ReactionDetail]]:
        grouped: dict[UUID, list[ReactionDetail]] = {}
        if message_ids:
            for reaction in await queries.list_memory_reactions(db=self.db, message_ids=message_ids, limit=5):
                grouped.setdefault(reaction.message_id, []).append(
                    ReactionDetail.model_validate(reaction, from_attributes=True)
                )
        return grouped

    def _render(self, message: ModelMessage) -> tuple[TranscriptRole, str]:
        match message:
            case ModelRequest():
                lines = [self._request_line(part=part) for part in message.parts]
                role = TranscriptRole.REQUEST
            case ModelResponse():
                lines = [self._response_line(part=part) for part in message.parts]
                role = TranscriptRole.RESPONSE

        return role, "\n".join(line for line in lines if line)[:MAX_TEXT]

    def _request_line(self, part: object) -> str:
        match part:
            case UserPromptPart(content=str() as content):
                return content
            case UserPromptPart(content=content):
                return "\n".join(item if isinstance(item, str) else "[attachment]" for item in content)
            case ToolReturnPart(content=BinaryContent()) if part.tool_name not in self.recall_tools:
                return f"[{part.tool_name} returned] [image]"
            case ToolReturnPart() if part.tool_name not in self.recall_tools:
                return f"[{part.tool_name} returned] {part.model_response_str()}"
            case _:
                return ""

    def _response_line(self, part: object) -> str:
        match part:
            case TextPart():
                return part.content
            case ToolCallPart() if part.tool_name not in self.recall_tools:
                return f"[called {part.tool_name}] {part.args_as_json_str()}"
            case _:
                return ""


def _visible(memory_actor_id: str) -> list[str]:
    if memory_actor_id == PUBLIC_MEMORY_ACTOR:
        return [PUBLIC_MEMORY_ACTOR]

    return [PUBLIC_MEMORY_ACTOR, memory_actor_id]
