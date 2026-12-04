from fastapi import APIRouter, Response, status

from tanuki.lib.dependencies import HealthProbeDep
from tanuki.schema.health import CheckStatus, HealthReport

router = APIRouter(tags=["health"])


@router.get("/livez")
async def read_liveness(health: HealthProbeDep, response: Response) -> HealthReport:
    return _respond(report=await health.check_liveness(), response=response)


@router.get("/readyz", responses={status.HTTP_503_SERVICE_UNAVAILABLE: {"model": HealthReport}})
async def read_readiness(health: HealthProbeDep, response: Response) -> HealthReport:
    return _respond(report=await health.check_readiness(), response=response)


@router.get("/startupz", responses={status.HTTP_503_SERVICE_UNAVAILABLE: {"model": HealthReport}})
async def read_startup(health: HealthProbeDep, response: Response) -> HealthReport:
    return _respond(report=await health.check_startup(), response=response)


def _respond(report: HealthReport, response: Response) -> HealthReport:
    if report.status is CheckStatus.UNHEALTHY:
        response.status_code = status.HTTP_503_SERVICE_UNAVAILABLE

    return report
