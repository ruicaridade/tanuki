from typing import Annotated

from fastapi import Depends

from tanuki.lib.database import CurrentDatabaseState, Database
from tanuki.proto.health import HealthProbeProtocol
from tanuki.services.health import HealthService


def get_health_service(db: Database, state: CurrentDatabaseState) -> HealthProbeProtocol:
    return HealthService(db=db, migration_heads=state["migration_heads"])


HealthProbeDep = Annotated[HealthProbeProtocol, Depends(get_health_service)]
