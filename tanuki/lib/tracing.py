import os
from collections.abc import Generator
from contextlib import contextmanager

from opentelemetry import trace
from opentelemetry.exporter.otlp.proto.http.trace_exporter import OTLPSpanExporter
from opentelemetry.sdk.resources import Resource
from opentelemetry.sdk.trace import TracerProvider
from opentelemetry.sdk.trace.export import BatchSpanProcessor
from opentelemetry.trace import Link, Span, SpanKind
from opentelemetry.trace.propagation.tracecontext import TraceContextTextMapPropagator
from pydantic_ai import Agent

SERVICE_NAME = "tanuki"
TRACE_HEADER = "traceparent"
EXPORTER_SETTING = "OTEL_EXPORTER_OTLP_ENDPOINT"

propagator = TraceContextTextMapPropagator()
tracer = trace.get_tracer("tanuki")


def configure_tracing(version: str) -> TracerProvider | None:
    if os.environ.get(EXPORTER_SETTING) is None:
        return None

    provider = TracerProvider(
        resource=Resource.create({"service.name": SERVICE_NAME, "service.version": version}),
    )
    provider.add_span_processor(BatchSpanProcessor(OTLPSpanExporter()))
    trace.set_tracer_provider(provider)
    Agent.instrument_all()
    return provider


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
