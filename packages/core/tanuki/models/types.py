from typing import Any, override

from pydantic import JsonValue
from sqlalchemy import Dialect
from sqlalchemy.dialects.postgresql import JSONB
from sqlalchemy.types import TypeDecorator

from tanuki.schema.avatar import BotAvatar
from tanuki.schema.bot import BotConfig
from tanuki.schema.conversation import Conversation
from tanuki.schema.harness import HarnessState
from tanuki.schema.subscription import SubscriptionFilter


class BotConfigPayload(TypeDecorator[BotConfig]):
    impl = JSONB
    cache_ok = True

    @override
    def process_bind_param(self, value: BotConfig | None, dialect: Dialect) -> dict[str, Any] | None:
        return None if value is None else value.model_dump(mode="json")

    @override
    def process_result_value(self, value: JsonValue, dialect: Dialect) -> BotConfig | None:
        return None if value is None else BotConfig.model_validate(value)


class BotAvatarPayload(TypeDecorator[BotAvatar]):
    impl = JSONB
    cache_ok = True

    @override
    def process_bind_param(self, value: BotAvatar | None, dialect: Dialect) -> dict[str, Any] | None:
        return None if value is None else value.model_dump(mode="json")

    @override
    def process_result_value(self, value: JsonValue, dialect: Dialect) -> BotAvatar | None:
        return None if value is None else BotAvatar.model_validate(value)


class SubscriptionFilterPayload(TypeDecorator[SubscriptionFilter]):
    impl = JSONB
    cache_ok = True

    @override
    def process_bind_param(self, value: SubscriptionFilter | None, dialect: Dialect) -> dict[str, Any] | None:
        return None if value is None else value.model_dump(mode="json")

    @override
    def process_result_value(self, value: JsonValue, dialect: Dialect) -> SubscriptionFilter | None:
        return None if value is None else SubscriptionFilter.model_validate(value)


class SessionContextPayload(TypeDecorator[HarnessState]):
    impl = JSONB(none_as_null=True)
    cache_ok = True

    @override
    def process_bind_param(self, value: HarnessState | None, dialect: Dialect) -> dict[str, Any] | None:
        return None if value is None else value.model_dump(mode="json")

    @override
    def process_result_value(self, value: JsonValue, dialect: Dialect) -> HarnessState | None:
        return None if value is None else HarnessState.model_validate(value)


class ConversationPayload(TypeDecorator[Conversation]):
    impl = JSONB(none_as_null=True)
    cache_ok = True

    @override
    def process_bind_param(self, value: Conversation | None, dialect: Dialect) -> dict[str, Any] | None:
        return None if value is None else value.model_dump(mode="json")

    @override
    def process_result_value(self, value: JsonValue, dialect: Dialect) -> Conversation | None:
        return None if value is None else Conversation.model_validate(value)
