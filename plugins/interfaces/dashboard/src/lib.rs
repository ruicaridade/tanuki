mod errors;
mod extensions;
mod management;
mod queries;
mod routes;
mod schema;
mod service;
mod shell;

use tanuki::http::OpenApiRouter;
use tanuki::prelude::*;

use crate::extensions::Extensions;

#[plugin("dashboard", roles(RouterHost))]
#[derive(Default)]
pub struct Dashboard;

#[async_trait]
impl Plugin for Dashboard {
    fn routes(&self) -> OpenApiRouter {
        routes::router().merge(shell::router()).merge(extensions::router()).fallback(management::forward)
    }

    async fn start(&self, starting: &mut Starting) -> Result {
        starting.supply(Arc::new(Extensions::load(starting.context.registry.plugins())));
        Ok(())
    }
}

impl RouterHost for Dashboard {
    fn collect_routes(&self, plugins: &[Arc<dyn Plugin>]) -> OpenApiRouter {
        let offered = plugins.iter().filter_map(|plugin| plugin.dashboard_routes());

        let routes =
            offered.fold(OpenApiRouter::new(), |routes, plugin| routes.merge(plugin.dashboard_routes()));
        routes.split_for_parts().0.into()
    }

    fn approvals_path(&self, bot: &str) -> Option<String> {
        Some(format!("#/bots/{bot}/permissions"))
    }

    fn bot_tab_path(&self, bot: &str, plugin: &str) -> Option<String> {
        Some(format!("#/bots/{bot}/{plugin}"))
    }
}
