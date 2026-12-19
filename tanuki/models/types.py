from typing import override

from pydantic import JsonValue, TypeAdapter
from sqlalchemy import Dialect
from sqlalchemy.dialects.postgresql import JSONB
from sqlalchemy.types import TypeDecorator

from tanuki.schema.avatar import BotAvatar
from tanuki.schema.bot import BotConfig
from tanuki.schema.harness import SessionContext
from tanuki.schema.subscription import SubscriptionFilter


class BotConfigPayload(TypeDecorator[BotConfig]):
    impl = JSONB
    cache_ok = True

    @override
    def process_bind_param(self, value: BotConfig | None, dialect: Dialect) -> object:
        return None if value is None else value.model_dump(mode="json")

    @override
    def process_result_value(self, value: object, dialect: Dialect) -> BotConfig | None:
        return None if value is None else BotConfig.model_validate(value)


class BotAvatarPayload(TypeDecorator[BotAvatar]):
    impl = JSONB
    cache_ok = True

    @override
    def process_bind_param(self, value: BotAvatar | None, dialect: Dialect) -> object:
        return None if value is None else value.model_dump(mode="json")

    @override
    def process_result_value(self, value: object, dialect: Dialect) -> BotAvatar | None:
        return None if value is None else BotAvatar.model_validate(value)


class SubscriptionFilterPayload(TypeDecorator[SubscriptionFilter]):
    impl = JSONB
    cache_ok = True

    @override
    def process_bind_param(self, value: SubscriptionFilter | None, dialect: Dialect) -> object:
        return None if value is None else value.model_dump(mode="json")

    @override
    def process_result_value(self, value: object, dialect: Dialect) -> SubscriptionFilter | None:
        return None if value is None else SubscriptionFilter.model_validate(value)


SESSION_CONTEXT = TypeAdapter(SessionContext)
MESSAGE = TypeAdapter(JsonValue)


class SessionContextPayload(TypeDecorator[SessionContext]):
    impl = JSONB
    cache_ok = True

    @override
    def process_bind_param(self, value: SessionContext | None, dialect: Dialect) -> object:
        return None if value is None else SESSION_CONTEXT.dump_python(value, mode="json")

    @override
    def process_result_value(self, value: object, dialect: Dialect) -> SessionContext | None:
        return None if value is None else SESSION_CONTEXT.validate_python(value)


class MessagePayload(TypeDecorator[JsonValue]):
    impl = JSONB
    cache_ok = True

    @override
    def process_result_value(self, value: object, dialect: Dialect) -> JsonValue:
        return MESSAGE.validate_python(value)
