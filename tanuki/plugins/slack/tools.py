from typing import ClassVar

from tanuki.plugins.slack.events import PLUGIN_NAME
from tanuki.plugins.slack.proto import SlackMessengerProtocol
from tanuki.plugins.slack.schema import SlackMessageCreate, SlackMessageQueued
from tanuki.tools.base import Tool, ToolContext, ToolScope, tool


class SlackTool(Tool):
    plugin: ClassVar[str] = PLUGIN_NAME

    def __init__(self, messenger: SlackMessengerProtocol) -> None:
        self.messenger = messenger

    @tool(
        "Post a message to a Slack channel or thread you're subscribed to. Your reply already goes where the "
        "message you're answering came from, so use this only to post somewhere else.",
        scope=ToolScope.CONNECTED,
    )
    async def send_slack_message(self, context: ToolContext, draft: SlackMessageCreate) -> SlackMessageQueued:
        requested = await self.messenger.plan_message(bot=context.bot, draft=draft, origin=context.origin)
        await context.events.emit(event=requested)
        return SlackMessageQueued(
            team_id=requested.team_id, channel_id=requested.channel_id, thread_ts=requested.thread_ts
        )
