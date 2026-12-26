mod queries;
mod routes;
mod schema;
mod tools;

use rust_embed::Embed;
use tanuki::http::OpenApiRouter;
use tanuki::prelude::*;

use crate::tools::NotesTool;

static MIGRATIONS: Migrator = sqlx::migrate!();

#[derive(Embed)]
#[folder = "dist"]
#[allow_missing = true]
struct Dashboard;

#[plugin("notes", roles(DashboardFrontend))]
#[derive(Default)]
pub struct Notes;

#[async_trait]
impl Plugin for Notes {
    fn permissions(&self) -> Vec<ToolPermission> {
        NotesTool::permissions()
    }

    fn migrations(&self) -> Option<&'static Migrator> {
        Some(&MIGRATIONS)
    }

    fn routes(&self) -> OpenApiRouter {
        routes::router()
    }

    async fn turn(&self, scope: &Scope, _context: &ToolContext) -> Result<PluginTurn> {
        Ok(PluginTurn::default().tool(Arc::new(NotesTool::new(scope.db().clone()))))
    }
}

impl DashboardFrontend for Notes {
    fn dashboard_assets(&self) -> DashboardAssets {
        DashboardAssets::of::<Dashboard>()
    }
}

#[hooks]
impl Notes {
    #[hook]
    async fn delete_notes(&self, bot: On<BotDeleted>, db: Db) -> Result {
        queries::delete_notes(&db, bot.bot_id).await
    }
}
