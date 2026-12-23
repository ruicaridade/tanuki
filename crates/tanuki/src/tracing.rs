use std::collections::HashMap;

use opentelemetry::Context;
use opentelemetry::propagation::TextMapPropagator;
use opentelemetry::trace::TraceContextExt;
use opentelemetry_sdk::propagation::TraceContextPropagator;
use tracing_opentelemetry::OpenTelemetrySpanExt;

pub use ::tracing::*;

const TRACE_HEADER: &str = "traceparent";

pub fn current_trace_parent() -> Option<String> {
    let mut carrier = HashMap::new();
    TraceContextPropagator::new().inject_context(&Span::current().context(), &mut carrier);
    carrier.remove(TRACE_HEADER)
}

pub fn remote_context(trace_parent: &str) -> Option<Context> {
    let carrier = HashMap::from([(TRACE_HEADER.to_owned(), trace_parent.to_owned())]);
    let context = TraceContextPropagator::new().extract(&carrier);
    context.span().span_context().is_valid().then_some(context)
}

pub fn continue_from(span: &Span, trace_parent: Option<&str>, linked: bool) {
    let Some(remote) = trace_parent.and_then(remote_context) else {
        return;
    };

    if linked {
        span.add_link(remote.span().span_context().clone());
    } else {
        let _ = span.set_parent(remote);
    }
}
