from collections.abc import AsyncIterator
from typing import override
from uuid import uuid7

from tanuki.lib.builtins import STAY_SILENT
from tanuki.models.bot import Bot
from tanuki.proto.bot import (
    BotConversationProtocol,
    BotEventConversationProtocol,
    BotRegistryProtocol,
    BotToolProtocol,
)
from tanuki.proto.harness import HarnessTurnProtocol
from tanuki.proto.instruction import BotPromptProtocol
from tanuki.schema.bot import BotChannel, BotMessageCreate, BotMessageDetail
from tanuki.schema.delivery import EventReply
from tanuki.schema.harness import (
    HarnessRole,
    HarnessStopReason,
    HarnessStreamEvent,
    HarnessToolCall,
    HarnessTurn,
)

MAX_TOOL_ROUNDS = 8


class BotConversationService(BotConversationProtocol, BotEventConversationProtocol):
    def __init__(
        self,
        registry: BotRegistryProtocol,
        turns: HarnessTurnProtocol,
        tools: BotToolProtocol,
        prompts: BotPromptProtocol,
    ) -> None:
        self.registry = registry
        self.turns = turns
        self.tools = tools
        self.prompts = prompts

    @override
    async def send_message(self, bot: Bot, message: BotMessageCreate) -> BotMessageDetail:
        session_id = message.session_id or f"tanuki-{uuid7().hex}"
        turn, _ = await self._converse(
            bot=bot,
            session_id=session_id,
            actor_id=message.actor_id,
            channel=BotChannel.API,
            context=None,
            text=message.text,
        )
        return BotMessageDetail(session_id=session_id, text=turn.text, stop_reason=turn.stop_reason)

    @override
    async def answer_event(
        self, bot: Bot, session_id: str, actor_id: str, context: str, text: str
    ) -> EventReply:
        turn, called = await self._converse(
            bot=bot,
            session_id=session_id,
            actor_id=actor_id,
            channel=BotChannel.EVENT,
            context=context,
            text=text,
        )
        return EventReply(text=turn.text, silent=STAY_SILENT in called)

    async def _converse(
        self,
        *,
        bot: Bot,
        session_id: str,
        actor_id: str,
        channel: BotChannel,
        context: str | None,
        text: str,
    ) -> tuple[HarnessTurn, set[str]]:
        await self.registry.ensure_ready(bot=bot)
        called: set[str] = set()

        turn = await _collect(
            events=self.turns.send_text(
                bot=bot,
                session_id=session_id,
                actor_id=actor_id,
                system_prompt=await self.prompts.compose_prompt(bot=bot, context=context),
                channel=channel,
                text=text,
            ),
        )

        for _ in range(MAX_TOOL_ROUNDS):
            if turn.stop_reason is not HarnessStopReason.TOOL_USE or not turn.tool_calls:
                break

            called.update(call.name for call in turn.tool_calls)
            results = [
                await self.tools.run_tool(bot=bot, session_id=session_id, channel=channel, call=call)
                for call in turn.tool_calls
            ]

            turn = await _collect(
                events=self.turns.send_tool_results(
                    bot=bot,
                    session_id=session_id,
                    actor_id=actor_id,
                    system_prompt=await self.prompts.compose_prompt(bot=bot, context=context),
                    channel=channel,
                    results=results,
                ),
            )

        return turn, called


async def _collect(events: AsyncIterator[HarnessStreamEvent]) -> HarnessTurn:
    text: list[str] = []
    names: dict[int, tuple[str, str]] = {}
    arguments: dict[int, list[str]] = {}
    resolved: set[str] = set()
    stop_reason: HarnessStopReason | None = None

    async for event in events:
        if event.message_start is not None and event.message_start.role is HarnessRole.ASSISTANT:
            text.clear()
            names.clear()
            arguments.clear()

        if event.content_block_start is not None:
            index = event.content_block_start.content_block_index
            start = event.content_block_start.start

            if start.tool_use is not None:
                names[index] = (start.tool_use.tool_use_id, start.tool_use.name)
                arguments[index] = []

            if start.tool_result is not None:
                resolved.add(start.tool_result.tool_use_id)

        if event.content_block_delta is not None:
            index = event.content_block_delta.content_block_index
            delta = event.content_block_delta.delta

            if delta.text is not None:
                text.append(delta.text)

            if delta.tool_use is not None:
                arguments.setdefault(index, []).append(delta.tool_use.arguments)

        if event.message_stop is not None:
            stop_reason = event.message_stop.stop_reason

    calls = [
        HarnessToolCall(tool_use_id=tool_use_id, name=name, arguments="".join(arguments.get(index, [])))
        for index, (tool_use_id, name) in sorted(names.items())
        if tool_use_id not in resolved
    ]
    return HarnessTurn(text="".join(text), stop_reason=stop_reason, tool_calls=calls)
