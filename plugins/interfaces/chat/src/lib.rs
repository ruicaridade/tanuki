mod errors;
mod events;
mod marker;
mod models;
mod queries;
mod routes;
mod schema;
mod service;
mod tracker;

use tanuki::http::OpenApiRouter;
use tanuki::prelude::*;

use crate::tracker::ThreadTracker;

static MIGRATIONS: Migrator = sqlx::migrate!();

#[plugin("chat", built_in, roles(DashboardRoutes))]
#[derive(Default)]
pub struct Chat;

#[async_trait]
impl Plugin for Chat {
    fn migrations(&self) -> Option<&'static Migrator> {
        Some(&MIGRATIONS)
    }

    fn routes(&self) -> OpenApiRouter {
        routes::router()
    }

    async fn turn(&self, scope: &Scope, context: &ToolContext) -> Result<PluginTurn> {
        let request = context.events.cause().and_then(|cause| cause.on::<BotTurnRequested>());
        let Some(request) = request.filter(|request| request.turn.origin_plugin.is_none()) else {
            return Ok(PluginTurn::default());
        };

        let sections = scope.get::<ThreadTracker>().await?.instruct(&request.turn, &context.bot).await?;

        if sections.is_empty() {
            return Ok(PluginTurn::default());
        }

        Ok(PluginTurn::default().instructions(sections.join("\n\n")))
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

    #[hook]
    async fn forget_threads(&self, bot: On<BotDeleted>, db: Db) -> Result {
        queries::delete_bot_threads(&db, bot.bot_id).await
    }

    #[hook]
    async fn forget_team_threads(&self, team: On<TeamDeleted>, db: Db) -> Result {
        queries::delete_team_threads(&db, team.team_id).await
    }
}
