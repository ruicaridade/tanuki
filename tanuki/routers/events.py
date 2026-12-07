from fastapi import APIRouter, Request, Response, status
from opentelemetry.trace import SpanKind

from tanuki.errors.plugin import PluginNotFoundError
from tanuki.lib.database import Database
from tanuki.lib.dependencies import EventSinkDep
from tanuki.lib.harness import CurrentRuntime
from tanuki.lib.tracing import event_span
from tanuki.schema.error import ErrorDetail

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
