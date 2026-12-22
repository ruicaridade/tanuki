import hashlib

from tanuki.models.bot import Bot
from tanuki.plugins.integrations.slack.events import SlackUninstallReason
from tanuki.plugins.integrations.slack.schema import (
    SlackManifest,
    SlackManifestAppHome,
    SlackManifestBotUser,
    SlackManifestDisplay,
    SlackManifestEvents,
    SlackManifestFeatures,
    SlackManifestOauth,
    SlackManifestScopes,
    SlackManifestSettings,
)
from tanuki.plugins.integrations.slack.setup import SlackSetup

EVENTS_PATH = "/events/slack"
CALLBACK_PATH = "/plugins/slack/oauth/callback"
APP_NAME_LIMIT = 35
APP_DESCRIPTION_LIMIT = 140
BOT_SCOPES = (
    "app_mentions:read",
    "channels:history",
    "chat:write",
    "files:read",
    "files:write",
    "groups:history",
    "im:history",
    "mpim:history",
    "reactions:read",
    "reactions:write",
    "users:read",
    "users:read.email",
)
BOT_EVENTS = (
    "app_mention",
    "message.channels",
    "message.groups",
    "message.im",
    "message.mpim",
    "reaction_added",
    "reaction_removed",
    SlackUninstallReason.APP_UNINSTALLED,
    SlackUninstallReason.TOKENS_REVOKED,
)


def build_manifest(bot: Bot, setup: SlackSetup) -> SlackManifest:
    return SlackManifest(
        display_information=SlackManifestDisplay(
            name=bot.display_name[:APP_NAME_LIMIT],
            description=_shorten(text=bot.description, limit=APP_DESCRIPTION_LIMIT),
        ),
        features=SlackManifestFeatures(
            bot_user=SlackManifestBotUser(display_name=bot.display_name, always_online=True),
            app_home=SlackManifestAppHome(messages_tab_enabled=True, messages_tab_read_only_enabled=False),
        ),
        oauth_config=SlackManifestOauth(
            redirect_urls=[setup.url(path=CALLBACK_PATH)],
            scopes=SlackManifestScopes(bot=list(BOT_SCOPES)),
        ),
        settings=SlackManifestSettings(
            event_subscriptions=SlackManifestEvents(
                request_url=setup.url(path=EVENTS_PATH),
                bot_events=list(BOT_EVENTS),
            ),
            org_deploy_enabled=False,
            socket_mode_enabled=False,
            token_rotation_enabled=False,
        ),
    )


def manifest_digest(manifest: SlackManifest) -> str:
    return hashlib.sha256(manifest.model_dump_json().encode()).hexdigest()


def _shorten(text: str, limit: int) -> str:
    return text if len(text) <= limit else f"{text[: limit - 1].rstrip()}…"
