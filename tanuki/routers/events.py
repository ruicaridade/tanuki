from typing import Annotated
from uuid import UUID

from fastapi import APIRouter, Depends, Query, Request, Response, status
from opentelemetry.trace import SpanKind

from tanuki.errors.plugin import PluginNotFoundError
from tanuki.lib.database import Database
from tanuki.lib.dependencies import AdminUser, EventSinkDep, ReactionDep, get_admin_user
from tanuki.lib.state import CurrentRuntime
from tanuki.lib.tracing import event_span
from tanuki.schema.error import ErrorDetail
from tanuki.schema.events.tanuki import HookFailed, HookFailureResolved, HookRetryRequested

router = APIRouter(tags=["events"])


@router.post("/events/{plugin}", responses={status.HTTP_404_NOT_FOUND: {"model": ErrorDetail}})
async def receive_events(
    plugin: str, request: Request, runtime: CurrentRuntime, sink: EventSinkDep, db: Database
) -> Response:
    source = runtime.plugin_registry.event_source(name=plugin)

    if source is None:
        raise PluginNotFoundError(name=plugin)

    with event_span(name=f"{plugin}.receive", trace_parent=None, linked=False, kind=SpanKind.SERVER) as span:
        ingress = await source.receive(request=request, db=db)
        span.set_attribute("tanuki.events", len(ingress.events))

        for event in ingress.events:
            await sink.emit(event=event)

    await db.commit()
    return ingress.response


@router.get("/hook-failures", dependencies=[Depends(get_admin_user)])
async def list_failures(
    reactions: ReactionDep, before: UUID | None = None, limit: Annotated[int, Query(ge=1, le=100)] = 50
) -> list[HookFailed]:
    return await reactions.failures(before=before, limit=limit)


@router.post("/hook-failures/{failure_id}/retry", status_code=status.HTTP_202_ACCEPTED)
async def retry_failure(
    failure_id: UUID, user: AdminUser, reactions: ReactionDep, db: Database
) -> HookRetryRequested:
    request = await reactions.retry(failure_id=failure_id, user_id=user.id)
    await db.commit()
    return request


@router.post("/hook-failures/{failure_id}/resolve")
async def resolve_failure(
    failure_id: UUID, user: AdminUser, reactions: ReactionDep, db: Database
) -> HookFailureResolved:
    resolved = await reactions.resolve(failure_id=failure_id, user_id=user.id)
    await db.commit()
    return resolved
