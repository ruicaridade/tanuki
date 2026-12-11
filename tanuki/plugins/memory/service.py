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
from tanuki.plugins.memory.proto import MemoryRecallProtocol
from tanuki.plugins.memory.schema import TranscriptExcerpt, TranscriptLine, TranscriptMatch, TranscriptRole

MAX_TEXT = 200_000


class MemoryService(MemoryRecallProtocol):
    def __init__(self, db: AsyncSession, recall_tools: frozenset[str]) -> None:
        self.db = db
        self.recall_tools = recall_tools

    async def record(
        self, bot: Bot, session_id: str, memory_actor_id: str, messages: list[ModelMessage]
    ) -> None:
        start = await queries.get_memory_message_count(db=self.db, session_id=session_id)
        await queries.create_memory_messages(
            db=self.db,
            session_id=session_id,
            bot_id=bot.id,
            memory_actor_id=memory_actor_id,
            start=start,
            entries=[(*self._render(message=message), message) for message in messages],
        )

    @override
    async def search(self, bot: Bot, memory_actor_id: str, query: str, limit: int) -> list[TranscriptMatch]:
        rows = await queries.list_memory_matches(
            db=self.db,
            bot_id=bot.id,
            memory_actor_ids=_visible(memory_actor_id=memory_actor_id),
            query=query,
            limit=limit,
        )
        return [
            TranscriptMatch(
                conversation_id=session_id,
                position=position,
                role=role,
                occurred_at=occurred_at,
                excerpt=excerpt,
            )
            for session_id, position, role, occurred_at, excerpt in rows
        ]

    @override
    async def read(
        self, bot: Bot, memory_actor_id: str, session_id: str, start: int, count: int
    ) -> TranscriptExcerpt:
        visible = await queries.exists_memory_session(
            db=self.db,
            session_id=session_id,
            bot_id=bot.id,
            memory_actor_ids=_visible(memory_actor_id=memory_actor_id),
        )

        if not visible:
            raise ConversationNotFoundError(conversation_id=session_id)

        found = await queries.list_memory_messages(
            db=self.db, session_id=session_id, start=start, count=count
        )
        return TranscriptExcerpt(
            conversation_id=session_id,
            total=await queries.get_memory_message_count(db=self.db, session_id=session_id),
            lines=[
                TranscriptLine(
                    position=message.position,
                    role=message.role,
                    occurred_at=message.created_at,
                    text=message.text,
                )
                for message in found
            ],
        )

    async def forget_bot(self, bot_id: UUID) -> None:
        await queries.delete_memory_messages(db=self.db, bot_id=bot_id)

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
