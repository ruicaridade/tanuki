from typing import override

from pydantic_ai.messages import ModelMessage, ModelMessagesTypeAdapter
from sqlalchemy import Dialect
from sqlalchemy.dialects.postgresql import JSONB
from sqlalchemy.types import TypeDecorator

from tanuki.schema.avatar import BotAvatar
from tanuki.schema.bot import BotConfig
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


class ModelMessagesPayload(TypeDecorator[list[ModelMessage]]):
    impl = JSONB
    cache_ok = True

    @override
    def process_bind_param(self, value: list[ModelMessage] | None, dialect: Dialect) -> object:
        return None if value is None else ModelMessagesTypeAdapter.dump_python(value, mode="json")

    @override
    def process_result_value(self, value: object, dialect: Dialect) -> list[ModelMessage] | None:
        return None if value is None else ModelMessagesTypeAdapter.validate_python(value)


class ModelMessagePayload(TypeDecorator[ModelMessage]):
    impl = JSONB
    cache_ok = True

    @override
    def process_bind_param(self, value: ModelMessage | None, dialect: Dialect) -> object:
        return None if value is None else ModelMessagesTypeAdapter.dump_python([value], mode="json")[0]

    @override
    def process_result_value(self, value: object, dialect: Dialect) -> ModelMessage | None:
        return None if value is None else ModelMessagesTypeAdapter.validate_python([value])[0]
