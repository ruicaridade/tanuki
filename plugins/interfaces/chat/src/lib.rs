mod errors;
mod events;
mod marker;
mod models;
mod queries;
mod routes;
mod schema;
mod service;
mod tracker;

use rust_embed::Embed;
use tanuki::http::OpenApiRouter;
use tanuki::prelude::*;

use crate::tracker::ThreadTracker;

static MIGRATIONS: Migrator = sqlx::migrate!();
const SETTLE: &str = "chat.settle";

#[derive(Embed)]
#[folder = "dist"]
#[allow_missing = true]
struct Dashboard;

#[plugin("chat", roles(DashboardFrontend, DashboardRoutes))]
#[derive(Default)]
pub struct Chat;

#[async_trait]
impl Plugin for Chat {
    fn migrations(&self) -> Option<&'static Migrator> {
        Some(&MIGRATIONS)
    }

    fn schedules(&self) -> Vec<Schedule> {
        vec![Schedule::new(SETTLE, "0 * * * * *")]
    }

    fn routes(&self) -> OpenApiRouter {
        routes::router()
    }

    async fn turn(&self, scope: &Scope, context: &ToolContext) -> Result<PluginTurn> {
        let request = context.events.cause().and_then(|cause| cause.on::<BotTurnRequested>());
        let Some(request) = request.filter(|request| request.turn.origin_plugin.is_none()) else {
            return Ok(PluginTurn::default());
        };

        if !scope.get::<ThreadTracker>().await?.is_thread(&request.turn).await? {
            return Ok(PluginTurn::default());
        }

        Ok(PluginTurn::default().instructions(marker::INSTRUCTIONS))
    }
}

impl DashboardFrontend for Chat {
    fn dashboard_assets(&self) -> DashboardAssets {
        DashboardAssets::of::<Dashboard>()
    }
}

impl DashboardRoutes for Chat {
    fn dashboard_routes(&self) -> OpenApiRouter {
        routes::router()
    }
}

#[hooks]
impl Chat {
    #[hook(when = |turn| turn.turn().origin_plugin.is_none() && TurnOutcome::read(turn.occurrence()).is_some())]
    async fn finish_thread(&self, turn: On<dyn TurnEvent>, tracker: Dep<ThreadTracker>) -> Result {
        match TurnOutcome::read(turn.occurrence()) {
            Some(outcome) => tracker.finish(turn.turn(), &outcome, turn.occurred_at()).await,
            None => Ok(()),
        }
    }

    #[hook(when = |schedule| schedule.name == SETTLE)]
    async fn settle(&self, schedule: On<ScheduleFired>, tracker: Dep<ThreadTracker>) -> Result {
        tracker.settle(schedule.at).await
    }

    #[hook]
    async fn forget_threads(&self, bot: On<BotDeleted>, db: Db) -> Result {
        queries::delete_bot_threads(&db, bot.bot_id).await
    }
}
