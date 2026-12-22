from typing import ClassVar

from tanuki.plugins.integrations.slack.apps import SlackApps
from tanuki.plugins.integrations.slack.events import (
    PLUGIN_NAME,
    SlackMessageReceived,
    SlackMessageRequested,
    SlackReply,
)
from tanuki.plugins.integrations.slack.messenger import SlackMessenger
from tanuki.plugins.integrations.slack.schema import (
    SlackAppDetail,
    SlackAvatarPreview,
    SlackAvatarPreviewCreate,
    SlackBotAppCreate,
    SlackFileCreate,
    SlackFileSharedDetail,
    SlackMessageCreate,
    SlackMessageQueued,
)
from tanuki.plugins.integrations.slack.transfers import SlackTransfers
from tanuki.plugins.integrations.slack.workspaces import SlackWorkspaces
from tanuki.proto import BotAccessProtocol, BotRegistryProtocol
from tanuki.schema.access import BotAccessLevel
from tanuki.tools.base import Tool, ToolContext, ToolGrant, ToolScope, tool


class SlackTool(Tool):
    plugin: ClassVar[str] = PLUGIN_NAME

    def __init__(self, transfers: SlackTransfers) -> None:
        self.transfers = transfers

    @tool(
        "Post a message to a Slack channel or thread you're subscribed to. Your reply already goes where the "
        "message you're answering came from, so use this only to post somewhere else.",
        scope=ToolScope.CONNECTED,
        external_write=False,
    )
    async def send_slack_message(self, context: ToolContext, draft: SlackMessageCreate) -> SlackMessageQueued:
        requested = SlackMessageRequested(
            bot_id=context.bot.id,
            **draft.model_dump(),
            initiator_user_id=context.speaker_user_id,
            hops=0 if context.origin is None else context.origin.hops + 1,
        )
        await context.events.emit(event=requested)
        return SlackMessageQueued(
            team_id=requested.team_id, channel_id=requested.channel_id, thread_ts=requested.thread_ts
        )

    @tool(
        "Share a file from your workspace in the Slack conversation you're answering, in the same thread, "
        "for people to download. Give its path in your workspace, and optionally a title and a message to "
        "post with it. Files over 25 MB can't be shared.",
        scope=ToolScope.ORIGIN,
        requires_workspace=True,
    )
    async def send_slack_file(self, context: ToolContext, upload: SlackFileCreate) -> SlackFileSharedDetail:
        return await self.transfers.share(
            bot=context.bot, origin=context.origin, workspace=context.files, upload=upload
        )


class SlackAppTool(Tool):
    external_write = False
    plugin: ClassVar[str] = PLUGIN_NAME
    grant: ClassVar[ToolGrant | None] = ToolGrant.BOT_BUILDER

    def __init__(
        self,
        registry: BotRegistryProtocol,
        access: BotAccessProtocol,
        workspaces: SlackWorkspaces,
        apps: SlackApps,
        messenger: SlackMessenger,
    ) -> None:
        self.registry = registry
        self.access = access
        self.workspaces = workspaces
        self.apps = apps
        self.messenger = messenger

    @tool(
        "Create a bot's own Slack app, or return the one it already has, in a workspace Tanuki has "
        "been granted. Leave team_id out to use the workspace this conversation is in. Creating takes a "
        "moment: while the result's status is pending, the install link is posted into this conversation "
        "once it's ready, for a Slack admin to open within 30 minutes. Until it's installed the bot can't "
        "read or post in Slack."
    )
    async def connect_slack_app(self, context: ToolContext, request: SlackBotAppCreate) -> SlackAppDetail:
        bot = await self.registry.get_bot(name=request.bot)
        for user_id in context.participants:
            await self.access.require(bot=bot, user_id=user_id, level=BotAccessLevel.EDIT)

        team_id = await self.workspaces.choose_team(team_id=request.team_id, origin=context.origin)
        return await self.apps.connect_app(bot=bot, team_id=team_id, reply=_reply(context=context))

    @tool(
        "Draw an avatar from preset parts and post the picture into this Slack conversation, under the "
        "bot's display name. Nothing is saved until create_bot or update_bot gets the avatar.",
        scope=ToolScope.ORIGIN,
    )
    async def preview_avatar(
        self, context: ToolContext, preview: SlackAvatarPreviewCreate
    ) -> SlackAvatarPreview:
        requested = await self.messenger.plan_preview(
            bot=context.bot, avatar=preview.avatar, title=preview.display_name, origin=context.origin
        )
        await context.events.emit(event=requested)
        return SlackAvatarPreview(channel_id=requested.channel_id, thread_ts=requested.thread_ts)


def _reply(context: ToolContext) -> SlackReply | None:
    origin = context.origin

    if not isinstance(origin, SlackMessageReceived):
        return None

    return SlackReply(
        bot_id=context.bot.id,
        team_id=origin.team_id,
        channel_id=origin.channel_id,
        thread_ts=origin.thread_root,
        initiator_user_id=context.speaker_user_id,
    )
