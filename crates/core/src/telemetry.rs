use std::any::Any;
use std::io::{IsTerminal, stderr};
use std::time::Duration;

use opentelemetry::trace::TracerProvider;
use opentelemetry::{KeyValue, global};
use opentelemetry_otlp::{MetricExporter, SpanExporter};
use opentelemetry_sdk::Resource;
use opentelemetry_sdk::metrics::SdkMeterProvider;
use opentelemetry_sdk::trace::SdkTracerProvider;
use tanuki::Result;
use tanuki::axum::extract::Request;
use tanuki::axum::middleware::Next;
use tanuki::axum::response::Response;
use tanuki::error::Unexpected;
use tanuki::http::{ErrorDetail, StatusCode};
use tanuki::tracing::{error, info, warn};
use tokio::task::spawn_blocking;
use tracing_subscriber::Layer;
use tracing_subscriber::filter::{LevelFilter, Targets};
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

pub const API: &str = "api";
pub const METER: &str = "tanuki";
const SERVICE: &str = "tanuki";
const EXPORTER_SETTING: &str = "OTEL_EXPORTER_OTLP_ENDPOINT";
const FLUSH_TIMEOUT: Duration = Duration::from_secs(5);

pub struct Telemetry(Option<Exporters>);

struct Exporters {
    traces: SdkTracerProvider,
    metrics: SdkMeterProvider,
}

impl Telemetry {
    pub fn start(version: &str) -> Result<Self> {
        let exporters = match std::env::var_os(EXPORTER_SETTING) {
            Some(_) => Some(Exporters::new(version)?),
            None => None,
        };
        let traces = exporters.as_ref().map(|exporters| {
            let ours = Targets::new()
                .with_default(LevelFilter::INFO)
                .with_target("dbos", LevelFilter::OFF)
                .with_target("rmcp", LevelFilter::OFF);

            tracing_opentelemetry::layer()
                .with_tracer(exporters.traces.tracer(SERVICE))
                .with_location(false)
                .with_threads(false)
                .with_filter(ours)
        });
        let lines = tracing_subscriber::fmt::layer()
            .with_writer(stderr)
            .with_ansi(stderr().is_terminal())
            .with_filter(
                Targets::new()
                    .with_default(LevelFilter::INFO)
                    .with_target("sqlx::postgres::notice", LevelFilter::WARN),
            );

        if tracing_subscriber::registry().with(lines).with(traces).try_init().is_err() {
            warn!("this process already has a tracing subscriber, so Tanuki uses that one");
        }

        Ok(Self(exporters))
    }

    pub async fn stop(self) {
        let Some(exporters) = self.0 else {
            return;
        };

        let flushed = spawn_blocking(move || {
            let traces = exporters.traces.shutdown_with_timeout(FLUSH_TIMEOUT);
            traces.and(exporters.metrics.shutdown_with_timeout(FLUSH_TIMEOUT))
        });

        match flushed.await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => warn!(?error, "couldn't export the last telemetry"),
            Err(error) => warn!(?error, "couldn't export the last telemetry"),
        }
    }
}

impl Exporters {
    fn new(version: &str) -> Result<Self> {
        let resource = Resource::builder()
            .with_service_name(SERVICE)
            .with_attribute(KeyValue::new("service.version", version.to_owned()))
            .build();
        let spans = SpanExporter::builder().with_http().build().map_err(Unexpected::new)?;
        let measurements = MetricExporter::builder().with_http().build().map_err(Unexpected::new)?;

        let traces =
            SdkTracerProvider::builder().with_resource(resource.clone()).with_batch_exporter(spans).build();
        let metrics =
            SdkMeterProvider::builder().with_resource(resource).with_periodic_exporter(measurements).build();
        global::set_meter_provider(metrics.clone());

        Ok(Self { traces, metrics })
    }
}

pub async fn log_access(request: Request, next: Next) -> Response {
    let method = request.method().clone();
    let path = without_addresses(request.uri().path());

    let response = next.run(request).await;

    info!(target: "tanuki::access", %method, path, status = response.status().as_u16(), "request answered");
    response
}

pub fn answer_panic(panic: Box<dyn Any + Send>) -> Response {
    let text = panic.downcast_ref::<String>().map(String::as_str);
    let reason = text.or_else(|| panic.downcast_ref::<&str>().copied());
    error!(reason, "a request panicked");
    ErrorDetail::response(StatusCode::INTERNAL_SERVER_ERROR, "Internal Server Error")
}

fn without_addresses(path: &str) -> String {
    let shown = |segment| match segment {
        email if str::contains(email, '@') || str::contains(email, "%40") => "[email]",
        plain => plain,
    };
    path.split('/').map(shown).collect::<Vec<_>>().join("/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_logged_path_names_nobody() {
        assert_eq!(without_addresses("/bots/scout/grants/ada%40example.org"), "/bots/scout/grants/[email]");
        assert_eq!(without_addresses("/bots/scout/grants/ada@example.org/"), "/bots/scout/grants/[email]/");
        assert_eq!(without_addresses("/bots/scout"), "/bots/scout");
    }
}
