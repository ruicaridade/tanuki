mod models;
mod queries;
mod routes;
mod schema;
mod service;

use tanuki::http::OpenApiRouter;
use tanuki::prelude::*;

#[plugin("activity", built_in, roles(DashboardRoutes))]
#[derive(Default)]
pub struct Activity;

#[async_trait]
impl Plugin for Activity {
    fn routes(&self) -> OpenApiRouter {
        routes::router()
    }
}

impl DashboardRoutes for Activity {
    fn dashboard_routes(&self) -> OpenApiRouter {
        routes::router()
    }
}
