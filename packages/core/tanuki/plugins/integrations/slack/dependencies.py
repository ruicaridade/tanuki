from typing import Annotated

from fastapi import Depends

from tanuki.lib.dependencies import BotRegistryDep, SubscriptionDep, TurnHistoryDep
from tanuki.lib.secrets import SecretSeal
from tanuki.lib.state import Database, EventSinkDep, PluginContextDep
from tanuki.plugin.resources import resource
from tanuki.plugins.integrations.slack.api import SlackApiService
from tanuki.plugins.integrations.slack.apps import SlackApps
from tanuki.plugins.integrations.slack.conversations import SlackConversations
from tanuki.plugins.integrations.slack.installations import SlackInstallations
from tanuki.plugins.integrations.slack.intake import SlackIntake
from tanuki.plugins.integrations.slack.messenger import SlackMessenger
from tanuki.plugins.integrations.slack.replies import SlackReplies
from tanuki.plugins.integrations.slack.setup import SlackSetup
from tanuki.plugins.integrations.slack.transfers import SlackTransfers
from tanuki.plugins.integrations.slack.workspaces import SlackWorkspaces

SlackApiDep = Annotated[SlackApiService, Depends(resource(kind=SlackApiService))]


async def get_secrets(tanuki: PluginContextDep) -> SecretSeal:
    return SecretSeal(key=tanuki.settings.secret_key)


SecretsDep = Annotated[SecretSeal, Depends(get_secrets)]


async def get_setup(tanuki: PluginContextDep, secrets: SecretsDep) -> SlackSetup:
    return SlackSetup(public_url=tanuki.settings.public_url, secrets=secrets)


SlackSetupDep = Annotated[SlackSetup, Depends(get_setup)]


async def get_installations(db: Database, secrets: SecretsDep) -> SlackInstallations:
    return SlackInstallations(db=db, secrets=secrets)


SlackInstallationsDep = Annotated[SlackInstallations, Depends(get_installations)]


async def get_workspaces(
    db: Database, api: SlackApiDep, secrets: SecretsDep, setup: SlackSetupDep, events: EventSinkDep
) -> SlackWorkspaces:
    return SlackWorkspaces(db=db, api=api, secrets=secrets, setup=setup, events=events)


SlackWorkspacesDep = Annotated[SlackWorkspaces, Depends(get_workspaces)]


async def get_apps(
    *,
    db: Database,
    api: SlackApiDep,
    secrets: SecretsDep,
    setup: SlackSetupDep,
    workspaces: SlackWorkspacesDep,
    events: EventSinkDep,
    subscriptions: SubscriptionDep,
) -> SlackApps:
    return SlackApps(
        db=db,
        api=api,
        secrets=secrets,
        setup=setup,
        workspaces=workspaces,
        events=events,
        subscriptions=subscriptions,
    )


SlackAppsDep = Annotated[SlackApps, Depends(get_apps)]


async def get_intake(tanuki: PluginContextDep, db: Database, secrets: SecretsDep) -> SlackIntake:
    return SlackIntake(db=db, secrets=secrets, store=tanuki.event_store, hop_limit=tanuki.settings.hop_limit)


async def get_conversations(
    tanuki: PluginContextDep,
    db: Database,
    api: SlackApiDep,
    installations: SlackInstallationsDep,
    history: TurnHistoryDep,
) -> SlackConversations:
    return SlackConversations(
        db=db, api=api, installations=installations, store=tanuki.event_store, history=history
    )


async def get_transfers(
    api: SlackApiDep, installations: SlackInstallationsDep, events: EventSinkDep
) -> SlackTransfers:
    return SlackTransfers(api=api, installations=installations, events=events)


SlackTransfersDep = Annotated[SlackTransfers, Depends(get_transfers)]


async def get_messenger(
    db: Database, api: SlackApiDep, installations: SlackInstallationsDep, events: EventSinkDep
) -> SlackMessenger:
    return SlackMessenger(db=db, api=api, installations=installations, events=events)


SlackMessengerDep = Annotated[SlackMessenger, Depends(get_messenger)]


async def get_replies(messenger: SlackMessengerDep, bots: BotRegistryDep) -> SlackReplies:
    return SlackReplies(messenger=messenger, bots=bots)
