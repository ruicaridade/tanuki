import os
from collections.abc import Generator
from contextlib import contextmanager

from opentelemetry import metrics, trace
from opentelemetry.exporter.otlp.proto.http.metric_exporter import OTLPMetricExporter
from opentelemetry.exporter.otlp.proto.http.trace_exporter import OTLPSpanExporter
from opentelemetry.sdk.metrics import MeterProvider
from opentelemetry.sdk.metrics.export import PeriodicExportingMetricReader
from opentelemetry.sdk.resources import Resource
from opentelemetry.sdk.trace import TracerProvider
from opentelemetry.sdk.trace.export import BatchSpanProcessor
from opentelemetry.trace import Link, Span, SpanKind
from opentelemetry.trace.propagation.tracecontext import TraceContextTextMapPropagator

SERVICE_NAME = "tanuki"
TRACE_HEADER = "traceparent"
EXPORTER_SETTING = "OTEL_EXPORTER_OTLP_ENDPOINT"

propagator = TraceContextTextMapPropagator()
tracer = trace.get_tracer("tanuki")
tool_counter = metrics.get_meter("tanuki").create_counter(
    name="tanuki.tool.calls", unit="{call}", description="Authorized Tanuki tool invocations"
)


@contextmanager
def tool_span(bot_id: str, bot_name: str, name: str, plugin: str | None) -> Generator[None]:
    attributes = {
        "tanuki.bot.id": bot_id,
        "tanuki.bot.name": bot_name,
        "tanuki.plugin": plugin or "api",
        "gen_ai.tool.name": name,
    }
    tool_counter.add(amount=1, attributes=attributes)
    with tracer.start_as_current_span(
        name="tanuki.tool.run", attributes=attributes, record_exception=False, set_status_on_exception=False
    ) as span:
        try:
            yield
        except BaseException:
            span.set_status(status=trace.StatusCode.ERROR)
            raise


def configure_telemetry(version: str) -> None:
    if os.environ.get(EXPORTER_SETTING) is None:
        return

    resource = Resource.create({"service.name": SERVICE_NAME, "service.version": version})
    tracer_provider = TracerProvider(resource=resource)
    tracer_provider.add_span_processor(BatchSpanProcessor(OTLPSpanExporter()))
    trace.set_tracer_provider(tracer_provider)
    metrics.set_meter_provider(
        MeterProvider(resource=resource, metric_readers=[PeriodicExportingMetricReader(OTLPMetricExporter())])
    )


def current_trace_parent() -> str | None:
    carrier: dict[str, str] = {}
    propagator.inject(carrier)
    return carrier.get(TRACE_HEADER)


@contextmanager
def event_span(name: str, trace_parent: str | None, linked: bool, kind: SpanKind) -> Generator[Span]:
    parent = propagator.extract({TRACE_HEADER: trace_parent}) if trace_parent is not None else None
    remote = trace.get_current_span(parent).get_span_context() if parent is not None else None

    if linked and remote is not None and remote.is_valid:
        with tracer.start_as_current_span(name, kind=kind, links=[Link(remote)]) as span:
            yield span
        return

    with tracer.start_as_current_span(name, context=parent, kind=kind) as span:
        yield span
