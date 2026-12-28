mod errors;
mod extensions;
mod management;
mod queries;
mod routes;
mod schema;
mod service;
mod shell;

use tanuki::http::Router;
use tanuki::prelude::*;

use crate::extensions::Extensions;

#[plugin("dashboard", built_in, roles(RouterHost))]
#[derive(Default)]
pub struct Dashboard;

#[async_trait]
impl Plugin for Dashboard {
    fn routes(&self) -> Router {
        routes::router().merge(shell::router()).merge(extensions::router()).fallback(management::forward)
    }

    async fn start(&self, starting: &mut Starting) -> Result {
        starting.supply(Arc::new(Extensions::load(starting.context.registry.plugins())));
        Ok(())
    }
}

impl RouterHost for Dashboard {
    fn collect_routes(&self, plugins: &[Arc<dyn Plugin>]) -> Router {
        let offered = plugins.iter().filter_map(|plugin| plugin.dashboard_routes());

        offered.fold(Router::new(), |routes, plugin| routes.merge(plugin.dashboard_routes()))
    }

    fn approvals_path(&self, _bot: &str) -> Option<String> {
        Some("#/home".to_owned())
    }

    fn bot_tab_path(&self, bot: &str, plugin: &str) -> Option<String> {
        Some(format!("#/bots/{bot}/{plugin}"))
    }
}
