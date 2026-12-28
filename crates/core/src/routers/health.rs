use tanuki::http::{Json, Router, StatusCode, get};
use tanuki::scope::Dep;

use crate::services::{CheckStatus, HealthReport, HealthService};

const LIVENESS: &str = "/livez";
const READINESS: &str = "/readyz";
const STARTUP: &str = "/startupz";

pub const PROBES: [&str; 3] = [LIVENESS, READINESS, STARTUP];

type Answer = (StatusCode, Json<HealthReport>);

pub fn router() -> Router {
    Router::new()
        .route(LIVENESS, get(read_liveness))
        .route(READINESS, get(read_readiness))
        .route(STARTUP, get(read_startup))
}

async fn read_liveness() -> Answer {
    answer(HealthReport::of(Vec::new()))
}

async fn read_readiness(health: Dep<HealthService>) -> Answer {
    answer(health.check_readiness().await)
}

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
