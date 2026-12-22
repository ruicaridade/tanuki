from typing import override

from tanuki.plugins.integrations.slack.events import DIRECT_CHANNEL, SlackMessageReceived
from tanuki.plugins.integrations.slack.messenger import SlackMessenger
from tanuki.proto import BotRegistryProtocol, ReplyProtocol
from tanuki.schema.events.bot import (
    BotReplyFailed,
    BotTurnCompleted,
    BotTurnEvent,
    BotTurnFailed,
    BotTurnSkipped,
)

FAILURE_REPLY = "Sorry, I couldn't answer that. Something went wrong on my side."
REFUSED_REPLY = (
    "Sorry, I couldn't post my reply here. Please ask me again, or ask for a shorter answer if it was long."
)
UNCONFIRMED_REPLY = (
    "I sent a reply, but Slack didn't confirm that it arrived. If you can't see it, please ask me again."
)
HOP_LIMIT_REACTION = "octagonal_sign"
ACCESS_REPLY = "You don't have access to {name} yet. Ask {owners} to share it with you."
ACCESS_ADMINS = "a Tanuki admin"


class SlackReplies(ReplyProtocol[SlackMessageReceived]):
    def __init__(self, messenger: SlackMessenger, bots: BotRegistryProtocol) -> None:
        self.messenger = messenger
        self.bots = bots

    @override
    async def post_reply(self, turn: BotTurnCompleted, origin: SlackMessageReceived) -> None:
        if turn.silent:
            await self._clear_typing(turn=turn, origin=origin)
            return

        await self.messenger.post_message(
            bot_id=turn.bot_id,
            team_id=origin.team_id,
            channel_id=origin.channel_id,
            thread_ts=origin.thread_root,
            text=turn.text,
            initiator_user_id=turn.initiator_user_id,
            reply_to_request_id=turn.causation_id,
        )

    @override
    async def apologise(self, turn: BotTurnFailed, origin: SlackMessageReceived) -> None:
        await self.messenger.post_message(
            bot_id=turn.bot_id,
            team_id=origin.team_id,
            channel_id=origin.channel_id,
            thread_ts=origin.thread_root,
            text=FAILURE_REPLY,
            initiator_user_id=turn.initiator_user_id,
        )

    @override
    async def report_undelivered(self, turn: BotReplyFailed, origin: SlackMessageReceived) -> None:
        await self.messenger.post_message(
            bot_id=turn.bot_id,
            team_id=origin.team_id,
            channel_id=origin.channel_id,
            thread_ts=origin.thread_root,
            text=UNCONFIRMED_REPLY if turn.uncertain else REFUSED_REPLY,
            initiator_user_id=turn.initiator_user_id,
        )

    @override
    async def mark_hop_limit(self, turn: BotTurnSkipped, origin: SlackMessageReceived) -> None:
        await self._clear_typing(turn=turn, origin=origin)
        await self.messenger.add_reaction(
            bot_id=turn.bot_id,
            team_id=origin.team_id,
            channel_id=origin.channel_id,
            ts=origin.ts,
            name=HOP_LIMIT_REACTION,
        )

    @override
    async def refuse_access(self, turn: BotTurnSkipped, origin: SlackMessageReceived) -> None:
        bot = await self.bots.find_bot(bot_id=turn.bot_id)

        if bot is None or origin.user_id is None:
            return

        text = ACCESS_REPLY.format(
            name=bot.display_name,
            owners=" or ".join(turn.owner_emails) if turn.owner_emails else ACCESS_ADMINS,
        )

        if origin.channel_type == DIRECT_CHANNEL:
            await self.messenger.post_message(
                bot_id=turn.bot_id,
                team_id=origin.team_id,
                channel_id=origin.channel_id,
                thread_ts=origin.thread_root,
                text=text,
            )
            return

        await self.messenger.post_ephemeral(
            bot_id=turn.bot_id,
            team_id=origin.team_id,
            channel_id=origin.channel_id,
            user_id=origin.user_id,
            thread_ts=origin.thread_root,
            text=text,
        )

    async def _clear_typing(self, turn: BotTurnEvent, origin: SlackMessageReceived) -> None:
        if origin.thread_root is None:
            return

        await self.messenger.clear_typing(
            bot_id=turn.bot_id,
            team_id=origin.team_id,
            channel_id=origin.channel_id,
            thread_ts=origin.thread_root,
        )
