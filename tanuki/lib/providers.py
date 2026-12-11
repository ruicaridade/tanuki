from functools import cached_property
from typing import TYPE_CHECKING

from tanuki.lib.events import EventSink
from tanuki.lib.secrets import SecretSeal
from tanuki.proto import (
    AgentBuilderProtocol,
    BotAccessProtocol,
    BotConversationProtocol,
    BotRegistryProtocol,
    BotSkillProtocol,
    BotTurnProtocol,
    ConnectionProtocol,
    HealthProtocol,
    IdentityProtocol,
    ReactionRecoveryProtocol,
    SubscriptionManageProtocol,
    TurnHistoryProtocol,
)
from tanuki.services.access import BotAccessService
from tanuki.services.agent_builder import AgentBuilderService
from tanuki.services.bot import BotService
from tanuki.services.bot_message import BotMessageService
from tanuki.services.bot_skill import BotSkillService
from tanuki.services.bot_turn import BotTurnService
from tanuki.services.connection import ConnectionService
from tanuki.services.health import HealthService
from tanuki.services.identity import IdentityService
from tanuki.services.reactions import ReactionService
from tanuki.services.subscription import SubscriptionService
from tanuki.services.turn_history import TurnHistoryService
from tanuki.tools.base import Tool
from tanuki.tools.bot_builder import BotBuilderTool
from tanuki.tools.connection import ConnectionTool
from tanuki.tools.profile import ProfileTool
from tanuki.tools.skill import SkillTool
from tanuki.tools.subscription import SubscriptionTool

if TYPE_CHECKING:
    from tanuki.lib.runtime import TanukiRuntime


class ServiceScope:
    def __init__(self, runtime: TanukiRuntime, events: EventSink) -> None:
        self.runtime = runtime
        self.events = events
        self.db = events.db

    @cached_property
    def health(self) -> HealthProtocol:
        return HealthService(
            db=self.db,
            migration_heads=self.runtime.migration_heads,
            check_timeout=self.runtime.settings.health_check_timeout,
        )

    @cached_property
    def identities(self) -> IdentityProtocol:
        return IdentityService(
            db=self.db, events=self.events, admin_emails=self.runtime.settings.admin_emails
        )

    @cached_property
    def access(self) -> BotAccessProtocol:
        return BotAccessService(db=self.db, events=self.events, identities=self.identities)

    @cached_property
    def bots(self) -> BotRegistryProtocol:
        return BotService(
            db=self.db,
            events=self.events,
            models=self.runtime.models,
            tools=self.runtime.plugin_registry.bot_tools,
        )

    @cached_property
    def subscriptions(self) -> SubscriptionManageProtocol:
        return SubscriptionService(db=self.db, events=self.events, catalog=self.runtime.plugin_registry)

    @cached_property
    def connections(self) -> ConnectionProtocol:
        return ConnectionService(
            db=self.db,
            events=self.events,
            secrets=SecretSeal(key=self.runtime.settings.secret_key),
            integrations=self.runtime.plugin_registry.integrations,
            identities=self.identities,
        )

    @cached_property
    def skills(self) -> BotSkillProtocol:
        return BotSkillService(db=self.db, events=self.events, reserved=self.runtime.skills.names)

    @cached_property
    def history(self) -> TurnHistoryProtocol:
        return TurnHistoryService(db=self.db, catalog=self.events.store.catalog)

    @cached_property
    def messages(self) -> BotConversationProtocol:
        return BotMessageService(db=self.db, events=self.events, history=self.history)

    @cached_property
    def reactions(self) -> ReactionRecoveryProtocol:
        return ReactionService(db=self.db, events=self.events, hooks=self.runtime.hooks)

    @cached_property
    def agents(self) -> AgentBuilderProtocol:
        tools: list[Tool] = [
            BotBuilderTool(
                db=self.db,
                registry=self.bots,
                access=self.access,
                models=self.runtime.models,
                tools=self.runtime.plugin_registry.bot_tools,
            ),
            ProfileTool(db=self.db, registry=self.bots),
            SkillTool(skills=self.skills),
            SubscriptionTool(
                db=self.db, subscriptions=self.subscriptions, catalog=self.runtime.plugin_registry
            ),
            ConnectionTool(registry=self.bots, access=self.access, connections=self.connections),
        ]
        return AgentBuilderService(
            tools=tools,
            access=self.access,
            workspace=self.runtime.workspace,
            skill_directories=self.runtime.skills.directories,
        )

    @cached_property
    def turns(self) -> BotTurnProtocol:
        return BotTurnService(
            agents=self.agents,
            db=self.db,
            models=self.runtime.models,
            workspace=self.runtime.workspace,
            plugins=self.runtime.plugin_registry,
            connections=self.connections,
            skills=self.skills,
            turn_timeout=self.runtime.settings.turn_timeout,
            request_limit=self.runtime.settings.turn_request_limit,
        )
