from collections.abc import AsyncIterator
from typing import override
from uuid import uuid7

from tanuki.lib.memory import PUBLIC_MEMORY_ACTOR, private_memory_actor
from tanuki.lib.prompts import BOT_TEMPLATE, render
from tanuki.models.bot import Bot
from tanuki.proto.bot import BotConversationProtocol, BotRegistryProtocol, BotToolProtocol, BotTurnProtocol
from tanuki.proto.event import EventSinkProtocol
from tanuki.proto.harness import HarnessTurnProtocol
from tanuki.proto.subscription import SubscriptionManageProtocol
from tanuki.schema.bot import BotMessageCreate, BotMessageDetail
from tanuki.schema.harness import (
    HarnessRole,
    HarnessStopReason,
    HarnessStreamEvent,
    HarnessToolCall,
    HarnessTurn,
)
from tanuki.schema.turn import TurnReply, parse_turn_reply
from tanuki.tools.base import ToolContext

MAX_TOOL_ROUNDS = 8
API_MEMORY_SCOPE = "api"


class BotConversationService(BotConversationProtocol, BotTurnProtocol):
    def __init__(
        self,
        *,
        registry: BotRegistryProtocol,
        turns: HarnessTurnProtocol,
        tools: BotToolProtocol,
        subscriptions: SubscriptionManageProtocol,
        events: EventSinkProtocol,
        skills: list[str],
    ) -> None:
        self.registry = registry
        self.skills = skills
        self.turns = turns
        self.tools = tools
        self.subscriptions = subscriptions
        self.events = events

    @override
    async def send_message(self, bot: Bot, message: BotMessageCreate) -> BotMessageDetail:
        session_id = message.session_id or f"tanuki-{uuid7().hex}"
        context = ToolContext(
            bot=bot,
            session_id=session_id,
            actor_id=message.actor_id,
            memory_actor_id=private_memory_actor(API_MEMORY_SCOPE, message.actor_id),
            origin=None,
            origin_plugin=None,
            connected=await self.subscriptions.connected_plugins(bot=bot),
            events=self.events,
        )
        turn = await self._converse(context=context, system_context=None, text=message.text)
        return BotMessageDetail(session_id=session_id, text=turn.text, stop_reason=turn.stop_reason)

    @override
    async def take_turn(self, context: ToolContext, system_context: str, text: str) -> TurnReply:
        turn = await self._converse(context=context, system_context=system_context, text=text)
        return parse_turn_reply(text=turn.text)

    async def _converse(self, context: ToolContext, system_context: str | None, text: str) -> HarnessTurn:
        bot = context.bot
        await self.registry.ensure_ready(bot=bot)
        system_prompt = render(
            template=BOT_TEMPLATE,
            bot=bot,
            context=system_context,
            skills=self.skills,
            public_memory=context.memory_actor_id == PUBLIC_MEMORY_ACTOR,
        )
        functions = self.tools.describe(context=context)

        turn = await _collect(
            events=self.turns.send_text(
                bot=bot,
                session_id=context.session_id,
                actor_id=context.memory_actor_id,
                system_prompt=system_prompt,
                functions=functions,
                text=text,
            ),
        )

        for _ in range(MAX_TOOL_ROUNDS):
            if turn.stop_reason is not HarnessStopReason.TOOL_USE or not turn.tool_calls:
                break

            results = [await self.tools.run_tool(context=context, call=call) for call in turn.tool_calls]

            turn = await _collect(
                events=self.turns.send_tool_results(
                    bot=bot,
                    session_id=context.session_id,
                    actor_id=context.memory_actor_id,
                    system_prompt=system_prompt,
                    functions=functions,
                    results=results,
                ),
            )

        return turn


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
