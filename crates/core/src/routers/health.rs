use tanuki::http::{Json, OpenApiRouter, StatusCode, routes};
use tanuki::scope::Dep;

use crate::services::{CheckStatus, HealthReport, HealthService};

const LIVENESS: &str = "/livez";
const READINESS: &str = "/readyz";
const STARTUP: &str = "/startupz";

pub const PROBES: [&str; 3] = [LIVENESS, READINESS, STARTUP];

type Answer = (StatusCode, Json<HealthReport>);

pub fn router() -> OpenApiRouter {
    OpenApiRouter::new()
        .routes(routes!(read_liveness))
        .routes(routes!(read_readiness))
        .routes(routes!(read_startup))
}

#[utoipa::path(get, path = LIVENESS, tag = "health", responses((status = OK, body = HealthReport)))]
async fn read_liveness() -> Answer {
    answer(HealthReport::of(Vec::new()))
}

#[utoipa::path(
    get,
    path = READINESS,
    tag = "health",
    responses((status = OK, body = HealthReport), (status = SERVICE_UNAVAILABLE, body = HealthReport))
)]
async fn read_readiness(health: Dep<HealthService>) -> Answer {
    answer(health.check_readiness().await)
}

#[utoipa::path(
    get,
    path = STARTUP,
    tag = "health",
    responses((status = OK, body = HealthReport), (status = SERVICE_UNAVAILABLE, body = HealthReport))
)]
async fn read_startup(health: Dep<HealthService>) -> Answer {
    answer(health.check_startup().await)
}

fn answer(report: HealthReport) -> Answer {
    let status = match report.status {
        CheckStatus::Healthy => StatusCode::OK,
        CheckStatus::Unhealthy => StatusCode::SERVICE_UNAVAILABLE,
    };
    (status, Json(report))
}
