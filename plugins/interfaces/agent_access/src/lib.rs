mod errors;
mod events;
mod messenger;
mod models;
mod queries;
mod routes;
mod schema;
mod server;
mod tokens;

use tanuki::http::OpenApiRouter;
use tanuki::prelude::*;

use crate::server::AgentEndpoint;

static MIGRATIONS: Migrator = sqlx::migrate!();

#[plugin("agent_access", built_in, roles(DashboardRoutes))]
#[derive(Default)]
pub struct AgentAccess;

#[async_trait]
impl Plugin for AgentAccess {
    fn migrations(&self) -> Option<&'static Migrator> {
        Some(&MIGRATIONS)
    }

    fn routes(&self) -> OpenApiRouter {
        routes::router()
    }

    async fn start(&self, starting: &mut Starting) -> Result {
        starting.supply(Arc::new(AgentEndpoint::new()));
        Ok(())
    }
}

impl DashboardRoutes for AgentAccess {
    fn dashboard_routes(&self) -> OpenApiRouter {
        routes::tokens()
    }
}
