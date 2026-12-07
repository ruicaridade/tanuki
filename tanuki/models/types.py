from typing import override

from sqlalchemy import Dialect
from sqlalchemy.dialects.postgresql import JSONB
from sqlalchemy.types import TypeDecorator

from tanuki.schema.bot import BotConfig
from tanuki.schema.events.base import EVENT, Event


class EventPayload(TypeDecorator[Event]):
    impl = JSONB
    cache_ok = True

    @override
    def process_bind_param(self, value: Event | None, dialect: Dialect) -> object:
        return None if value is None else EVENT.dump_python(value, mode="json")

    @override
    def process_result_value(self, value: object, dialect: Dialect) -> Event | None:
        return None if value is None else EVENT.validate_python(value)


class BotConfigPayload(TypeDecorator[BotConfig]):
    impl = JSONB
    cache_ok = True

    @override
    def process_bind_param(self, value: BotConfig | None, dialect: Dialect) -> object:
        return None if value is None else value.model_dump(mode="json")

    @override
    def process_result_value(self, value: object, dialect: Dialect) -> BotConfig | None:
        return None if value is None else BotConfig.model_validate(value)
