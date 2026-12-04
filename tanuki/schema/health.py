from enum import StrEnum

from tanuki.schema.base import Schema


class CheckStatus(StrEnum):
    HEALTHY = "healthy"
    UNHEALTHY = "unhealthy"


class CheckName(StrEnum):
    DATABASE = "database"
    MIGRATIONS = "migrations"


class CheckFailure(StrEnum):
    TIMEOUT = "timeout"
    UNAVAILABLE = "unavailable"
    OUTDATED = "outdated"


class HealthCheck(Schema):
    name: CheckName
    status: CheckStatus
    failure: CheckFailure | None = None


class HealthReport(Schema):
    status: CheckStatus
    checks: list[HealthCheck]
