from typing import ClassVar

from tanuki.plugins.capabilities.memory.proto import MemoryRecallProtocol
from tanuki.plugins.capabilities.memory.schema import (
    PLUGIN_NAME,
    TranscriptExcerpt,
    TranscriptMatch,
    TranscriptRead,
    TranscriptSearch,
)
from tanuki.plugins.capabilities.memory.snapshot import MemoryDescription, MemoryQuery, MemoryResult, describe
from tanuki.tools.base import Tool, ToolContext, tool


class MemoryTool(Tool):
    external_write = False
    plugin: ClassVar[str] = PLUGIN_NAME

    def __init__(self, memory: MemoryRecallProtocol) -> None:
        self.memory = memory

    @tool("Inspect the SQLite tables, columns and relationships available in your memory.")
    async def describe_memory(self) -> MemoryDescription:
        return describe()

    @tool(
        "Run one read-only SQLite SELECT over your visible messages and reaction history. "
        "Use describe_memory for the schema. Optional filters scope the messages before SQL runs."
    )
    async def query_memory(self, context: ToolContext, query: MemoryQuery) -> MemoryResult:
        return await self.memory.query(bot=context.bot, memory_actor_id=context.memory_actor_id, query=query)

    @tool(
        "Search transcripts by keyword or exact emoji name. Returns up to five recent reaction changes "
        "per message. Use read_conversation for surrounding context. Try fewer words if nothing matches."
    )
    async def search_memory(self, context: ToolContext, search: TranscriptSearch) -> list[TranscriptMatch]:
        return await self.memory.search(
            bot=context.bot, memory_actor_id=context.memory_actor_id, query=search.query, limit=search.limit
        )

    @tool(
        "Read a stretch of one of your past conversations word for word, from a position onwards. "
        "Positions start at 0; total says how many messages the conversation has."
    )
    async def read_conversation(self, context: ToolContext, target: TranscriptRead) -> TranscriptExcerpt:
        return await self.memory.read(
            bot=context.bot,
            memory_actor_id=context.memory_actor_id,
            session_id=target.conversation_id,
            start=target.start,
            count=target.count,
        )
