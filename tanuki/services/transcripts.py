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

from tanuki.errors.session import SessionConflictError, SessionNotFoundError
from tanuki.lib.memory import visible_memory_actors
from tanuki.models.bot import Bot
from tanuki.models.session import BotSession
from tanuki.queries import session as sessions
from tanuki.schema.transcript import TranscriptExcerpt, TranscriptLine, TranscriptMatch, TranscriptRole

MAX_TEXT = 200_000
RECALL_TOOLS = frozenset({"search_memory", "read_conversation"})


class TranscriptStore:
    def __init__(self, db: AsyncSession) -> None:
        self.db = db

    async def open_session(self, bot: Bot, session_id: str, memory_actor_id: str) -> BotSession:
        if not await sessions.exists_session(db=self.db, session_id=session_id):
            return await sessions.create_session(
                db=self.db, session_id=session_id, bot_id=bot.id, memory_actor_id=memory_actor_id
            )

        session = await sessions.get_session(db=self.db, session_id=session_id, lock=True)

        if session.bot_id != bot.id or session.memory_actor_id != memory_actor_id:
            raise SessionConflictError(session_id=session_id)

        return session

    async def record(
        self,
        session: BotSession,
        messages: list[ModelMessage],
        context: list[ModelMessage],
        workspace_id: str | None,
        browser_id: str | None,
    ) -> None:
        entries = [(*_render_message(message=message), message) for message in messages]

        await sessions.create_session_messages(
            db=self.db, session_id=session.id, start=session.message_count, entries=entries
        )
        await sessions.update_session(
            db=self.db,
            session=session,
            context=context,
            message_count=session.message_count + len(entries),
            workspace_id=workspace_id,
            browser_id=browser_id,
        )

    async def search(self, bot: Bot, memory_actor_id: str, query: str, limit: int) -> list[TranscriptMatch]:
        rows = await sessions.list_session_matches(
            db=self.db,
            bot_id=bot.id,
            memory_actor_ids=visible_memory_actors(memory_actor_id=memory_actor_id),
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

    async def read(
        self, bot: Bot, memory_actor_id: str, session_id: str, start: int, count: int
    ) -> TranscriptExcerpt:
        if not await sessions.exists_session(db=self.db, session_id=session_id):
            raise SessionNotFoundError(session_id=session_id)

        session = await sessions.get_session(db=self.db, session_id=session_id, lock=False)
        visible = visible_memory_actors(memory_actor_id=memory_actor_id)

        if session.bot_id != bot.id or session.memory_actor_id not in visible:
            raise SessionNotFoundError(session_id=session_id)

        found = await sessions.list_session_messages(
            db=self.db, session_id=session_id, start=start, count=count
        )
        return TranscriptExcerpt(
            conversation_id=session_id,
            total=session.message_count,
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


def _render_message(message: ModelMessage) -> tuple[TranscriptRole, str]:
    match message:
        case ModelRequest():
            lines = [_request_line(part=part) for part in message.parts]
            role = TranscriptRole.REQUEST
        case ModelResponse():
            lines = [_response_line(part=part) for part in message.parts]
            role = TranscriptRole.RESPONSE

    return role, "\n".join(line for line in lines if line)[:MAX_TEXT]


def _request_line(part: object) -> str:
    match part:
        case UserPromptPart(content=str() as content):
            return content
        case UserPromptPart(content=content):
            return "\n".join(item if isinstance(item, str) else "[attachment]" for item in content)
        case ToolReturnPart(content=BinaryContent()) if part.tool_name not in RECALL_TOOLS:
            return f"[{part.tool_name} returned] [image]"
        case ToolReturnPart() if part.tool_name not in RECALL_TOOLS:
            return f"[{part.tool_name} returned] {part.model_response_str()}"
        case _:
            return ""


def _response_line(part: object) -> str:
    match part:
        case TextPart():
            return part.content
        case ToolCallPart() if part.tool_name not in RECALL_TOOLS:
            return f"[called {part.tool_name}] {part.args_as_json_str()}"
        case _:
            return ""
