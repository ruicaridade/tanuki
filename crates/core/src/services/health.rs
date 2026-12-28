use std::time::Duration;

use tanuki::Result;
use tanuki::context::Context;
use tanuki::db::Db;
use tanuki::schema::schema;
use tanuki::scope::{Dep, Service};
use tanuki::tracing::{error, warn};
use tokio::time::timeout;

use crate::migrations;
use crate::queries::health as queries;

#[schema]
pub enum CheckStatus {
    Healthy,
    Unhealthy,
}

#[schema]
pub enum CheckName {
    Database,
    Migrations,
}

#[schema]
pub enum CheckFailure {
    Timeout,
    Unavailable,
    Outdated,
}

#[schema]
pub struct HealthCheck {
    pub name: CheckName,
    pub status: CheckStatus,
    pub failure: Option<CheckFailure>,
}

#[schema]
pub struct HealthReport {
    pub status: CheckStatus,
    pub checks: Vec<HealthCheck>,
}

#[derive(Service)]
pub struct HealthService {
    db: Db,
    context: Dep<Context>,
}

impl HealthService {
    pub async fn check_readiness(&self) -> HealthReport {
        HealthReport::of(vec![self.check(CheckName::Database, self.probe_database()).await])
    }

    pub async fn check_startup(&self) -> HealthReport {
        let database = self.check(CheckName::Database, self.probe_database()).await;
        let migrations = match database.status {
            CheckStatus::Healthy => self.check(CheckName::Migrations, self.probe_migrations()).await,
            CheckStatus::Unhealthy => HealthCheck::of(CheckName::Migrations, Some(CheckFailure::Unavailable)),
        };

        HealthReport::of(vec![database, migrations])
    }

    async fn probe_database(&self) -> Result<Option<CheckFailure>> {
        queries::ping(&self.db).await?;
        Ok(None)
    }

    async fn probe_migrations(&self) -> Result<Option<CheckFailure>> {
        for (table, migrator) in migrations::owned(self.context.registry.plugins()) {
            let applied = queries::list_applied_migrations(&self.db, &table).await?;
            let expected = migrations::expected(&migrator);

            if applied != expected {
                warn!(table, ?applied, ?expected, "database schema is not at the expected revision");
                return Ok(Some(CheckFailure::Outdated));
            }
        }

        Ok(None)
    }

    async fn check(
        &self,
        name: CheckName,
        probe: impl Future<Output = Result<Option<CheckFailure>>>,
    ) -> HealthCheck {
        let limit = Duration::from_secs_f64(self.context.settings.health_check_timeout);

        let failure = match timeout(limit, probe).await {
            Ok(Ok(failure)) => failure,
            Ok(Err(error)) => {
                error!(check = %name, ?error, "health check failed");
                Some(CheckFailure::Unavailable)
            }
            Err(_) => {
                warn!(check = %name, "health check timed out");
                Some(CheckFailure::Timeout)
            }
        };

        HealthCheck::of(name, failure)
    }
}

impl HealthCheck {
    fn of(name: CheckName, failure: Option<CheckFailure>) -> Self {
        let status = if failure.is_none() { CheckStatus::Healthy } else { CheckStatus::Unhealthy };
        Self { name, status, failure }
    }
}

impl HealthReport {
    pub fn of(checks: Vec<HealthCheck>) -> Self {
        let failed = checks.iter().any(|check| check.status == CheckStatus::Unhealthy);
        Self { status: if failed { CheckStatus::Unhealthy } else { CheckStatus::Healthy }, checks }
    }
}
