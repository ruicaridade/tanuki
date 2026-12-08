from tanuki.proto.agent import TranscriptSearchProtocol
from tanuki.schema.transcript import TranscriptExcerpt, TranscriptMatch, TranscriptRead, TranscriptSearch
from tanuki.tools.base import Tool, ToolContext, tool


class MemoryTool(Tool):
    def __init__(self, transcripts: TranscriptSearchProtocol) -> None:
        self.transcripts = transcripts

    @tool(
        "Search everything you remember: the full transcripts of your past conversations, including this "
        "one. Returns matching messages with their conversation and position; read around a match with "
        "read_conversation when you need the exact words or what led up to it. Search again with other "
        "words before deciding you don't know something."
    )
    async def search_memory(self, context: ToolContext, search: TranscriptSearch) -> list[TranscriptMatch]:
        return await self.transcripts.search(
            bot=context.bot, memory_actor_id=context.memory_actor_id, query=search.query, limit=search.limit
        )

    @tool(
        "Read a stretch of one of your past conversations word for word, from a position onwards. "
        "Positions start at 0; total says how many messages the conversation has."
    )
    async def read_conversation(self, context: ToolContext, target: TranscriptRead) -> TranscriptExcerpt:
        return await self.transcripts.read(
            bot=context.bot,
            memory_actor_id=context.memory_actor_id,
            session_id=target.conversation_id,
            start=target.start,
            count=target.count,
        )
