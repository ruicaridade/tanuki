import asyncio
import logging
from collections.abc import Awaitable, Callable, Mapping

from sqlalchemy.exc import SQLAlchemyError
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.queries import health
from tanuki.schema.health import CheckFailure, CheckName, CheckStatus, HealthCheck, HealthReport

logger = logging.getLogger(__name__)


class HealthService:
    def __init__(
        self, db: AsyncSession, migration_heads: Mapping[str, frozenset[str]], check_timeout: float
    ) -> None:
        self.db = db
        self.migration_heads = migration_heads
        self.check_timeout = check_timeout

    async def check_liveness(self) -> HealthReport:
        return _summarize(checks=[])

    async def check_readiness(self) -> HealthReport:
        database = await self._run_check(name=CheckName.DATABASE, probe=self._probe_database)
        return _summarize(checks=[database])

    async def check_startup(self) -> HealthReport:
        database = await self._run_check(name=CheckName.DATABASE, probe=self._probe_database)

        if database.status is CheckStatus.UNHEALTHY:
            migrations = HealthCheck(
                name=CheckName.MIGRATIONS,
                status=CheckStatus.UNHEALTHY,
                failure=CheckFailure.UNAVAILABLE,
            )
            return _summarize(checks=[database, migrations])

        migrations = await self._run_check(name=CheckName.MIGRATIONS, probe=self._probe_migrations)
        return _summarize(checks=[database, migrations])

    async def _probe_database(self) -> CheckFailure | None:
        await health.ping(db=self.db)
        return None

    async def _probe_migrations(self) -> CheckFailure | None:
        for table, expected in self.migration_heads.items():
            applied = await health.list_applied_migrations(db=self.db, version_table=table)

            if applied != expected:
                logger.warning(
                    "database schema is not at the expected revision",
                    extra={"table": table, "applied": sorted(applied), "expected": sorted(expected)},
                )
                return CheckFailure.OUTDATED

        return None

    async def _run_check(
        self,
        name: CheckName,
        probe: Callable[[], Awaitable[CheckFailure | None]],
    ) -> HealthCheck:
        try:
            async with asyncio.timeout(self.check_timeout):
                failure = await probe()
        except TimeoutError:
            logger.warning("health check timed out", extra={"check": name})
            return HealthCheck(name=name, status=CheckStatus.UNHEALTHY, failure=CheckFailure.TIMEOUT)
        except SQLAlchemyError, OSError:
            logger.exception("health check failed", extra={"check": name})
            return HealthCheck(name=name, status=CheckStatus.UNHEALTHY, failure=CheckFailure.UNAVAILABLE)

        if failure is not None:
            return HealthCheck(name=name, status=CheckStatus.UNHEALTHY, failure=failure)

        return HealthCheck(name=name, status=CheckStatus.HEALTHY)


def _summarize(checks: list[HealthCheck]) -> HealthReport:
    failed = any(check.status is CheckStatus.UNHEALTHY for check in checks)
    return HealthReport(status=CheckStatus.UNHEALTHY if failed else CheckStatus.HEALTHY, checks=checks)
