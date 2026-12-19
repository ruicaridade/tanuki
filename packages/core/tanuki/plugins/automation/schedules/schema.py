import re
from datetime import UTC, datetime
from typing import Annotated, Self, cast
from uuid import UUID
from zoneinfo import ZoneInfo, ZoneInfoNotFoundError

from croniter import croniter
from pydantic import AfterValidator, AwareDatetime, StringConstraints, model_validator

from tanuki.plugins.automation.schedules.events import ScheduleTriggered
from tanuki.schema.base import Schema
from tanuki.schema.events.bot import TurnDelivery
from tanuki.schema.subscription import (
    SubscriptionCondition,
    SubscriptionCreate,
    SubscriptionFilter,
    SubscriptionInstruction,
    SubscriptionOperator,
)

CRON_FIELDS = 5
SCHEDULE_PREFIX = "schedules:"


def bot_prefix(bot_id: UUID) -> str:
    return f"{SCHEDULE_PREFIX}{bot_id}:"


def validate_cron(value: str) -> str:
    if len(value.split()) != CRON_FIELDS or re.search(r"(?i)\br\b", value):
        raise ValueError("Use a fixed five-field cron expression such as '0 8 * * *'")

    if not croniter.is_valid(expression=value, strict=True):
        raise ValueError("Use a valid five-field cron expression")

    return value


def validate_timezone(value: str) -> str:
    try:
        ZoneInfo(value)
    except (ZoneInfoNotFoundError, ValueError) as error:
        raise ValueError("Use an IANA time zone such as Europe/London") from error

    return value


class ScheduleTiming(Schema):
    cron: Annotated[str, StringConstraints(max_length=128), AfterValidator(validate_cron)] | None = None
    run_at: AwareDatetime | None = None
    timezone: Annotated[str, StringConstraints(max_length=100), AfterValidator(validate_timezone)] = "UTC"

    @model_validator(mode="after")
    def check_timing(self) -> Self:
        if (self.run_at is None) == (self.cron is None):
            raise ValueError("Supply either run_at with an offset or a five-field cron")
        return self

    @classmethod
    def from_filter(cls, event_filter: SubscriptionFilter) -> Self:
        conditions = event_filter.conditions
        values = {condition.field: condition.value for condition in conditions}

        if (
            event_filter.in_conversation
            or len(values) != len(conditions)
            or any(not isinstance(value, str) for value in values.values())
            or any(condition.operator != SubscriptionOperator.EQUALS for condition in conditions)
        ):
            raise ValueError("Use a run_at or cron equality and optionally one timezone equality")

        return cls.model_validate(values)

    @property
    def dbos_cron(self) -> str:
        if self.cron is None:
            raise ValueError("A single occurrence has no cron")
        return f"0 {self.cron}"

    def next_after(self, after: datetime) -> datetime:
        if self.run_at is not None:
            return self.run_at.astimezone(UTC)
        local = after.astimezone(ZoneInfo(self.timezone))
        occurrences = croniter(expr_format=self.dbos_cron, start_time=local, second_at_beginning=True)
        candidate = cast(datetime, occurrences.get_next(ret_type=datetime))
        while candidate.fold:
            candidate = cast(datetime, occurrences.get_next(ret_type=datetime))

        return candidate.astimezone(UTC)


class ScheduleCreate(ScheduleTiming):
    instruction: SubscriptionInstruction
    expires_at: AwareDatetime | None = None

    def subscription(self) -> SubscriptionCreate:
        return SubscriptionCreate(
            event_type=ScheduleTriggered.type,
            filter=SubscriptionFilter(
                conditions=[
                    SubscriptionCondition(
                        field="run_at" if self.run_at else "cron",
                        operator=SubscriptionOperator.EQUALS,
                        value=self.run_at.isoformat() if self.run_at else self.cron,
                    ),
                    SubscriptionCondition(
                        field="timezone", operator=SubscriptionOperator.EQUALS, value=self.timezone
                    ),
                ]
            ),
            delivery=TurnDelivery.NONE,
            instruction=self.instruction,
            expires_at=self.expires_at,
        )


class ScheduleDetail(Schema):
    verification_pending: bool = False
    subscription_id: UUID
    next_run: datetime


class ScheduleRunCreate(Schema):
    subscription_id: UUID


class ScheduleRunDetail(Schema):
    event_id: UUID
