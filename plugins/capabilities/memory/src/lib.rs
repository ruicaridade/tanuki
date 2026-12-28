mod errors;
mod facts;
mod functions;
mod models;
mod queries;
mod routes;
mod schema;
mod service;
mod snapshot;
mod teams;
mod tools;

use std::sync::LazyLock;

use include_dir::{Dir, include_dir};
use rust_embed::Embed;
use serde_json::json;
use tanuki::http::OpenApiRouter;
use tanuki::memory::PUBLIC_MEMORY_ACTOR;
use tanuki::prelude::*;
use tanuki::prompts::Prompts;
use tanuki::services::Visibility;

use crate::facts::FactService;
use crate::service::MemoryService;
use crate::snapshot::SnapshotReader;
use crate::teams::TeamMemoryService;
use crate::tools::{MemoryTool, TeamMemoryTool};

static MIGRATIONS: Migrator = sqlx::migrate!();
static TEMPLATES: Dir = include_dir!("$CARGO_MANIFEST_DIR/prompts");
static PROMPTS: LazyLock<Prompts> = LazyLock::new(|| Prompts::embedded(&TEMPLATES));

#[derive(Embed)]
#[folder = "dist"]
#[allow_missing = true]
struct Dashboard;

#[plugin("memory", built_in, roles(DashboardFrontend))]
#[derive(Default)]
pub struct Memory;

#[async_trait]
impl Plugin for Memory {
    fn permissions(&self) -> Vec<ToolPermission> {
        MemoryTool::permissions().into_iter().chain(TeamMemoryTool::permissions()).collect()
    }

    fn migrations(&self) -> Option<&'static Migrator> {
        Some(&MIGRATIONS)
    }

    fn routes(&self) -> OpenApiRouter {
        routes::router()
    }

    async fn start(&self, starting: &mut Starting) -> Result {
        starting.supply(Arc::new(SnapshotReader::default()));
        Ok(())
    }

    async fn turn(&self, scope: &Scope, context: &ToolContext) -> Result<PluginTurn> {
        let memory = scope.get::<MemoryService>().await?;
        let facts = scope.get::<FactService>().await?;
        let public = context.memory_actor_id == PUBLIC_MEMORY_ACTOR;
        let team_memory = scope.get::<TeamMemoryService>().await?;
        let on_team = !team_memory.teams(context).await?.is_empty();
        let instructions =
            json!({ "public": public, "known": facts.knows(context).await?, "on_team": on_team });
        let context = context.clone();

        let mut turn = PluginTurn::default().tool(Arc::new(MemoryTool::new(memory.clone(), facts)));

        if on_team {
            turn = turn.tool(Arc::new(TeamMemoryTool::new(team_memory)));
        }

        Ok(turn
            .instructions(PROMPTS.render("memory.md.j2", instructions)?)
            .on_finish(async move |messages| memory.record(&context, &messages).await))
    }
}

impl DashboardFrontend for Memory {
    fn dashboard_assets(&self) -> DashboardAssets {
        DashboardAssets::of::<Dashboard>()
    }
}

#[hooks]
impl Memory {
    #[hook(silent_failure)]
    async fn remember_reaction(&self, reaction: On<dyn ReplyReaction>, db: Db) -> Result {
        queries::create_reaction(&db, &reaction).await
    }

    #[hook]
    async fn restrict_conversations(
        &self,
        narrowed: On<dyn VisibilityNarrowed>,
        db: Db,
        visibility: Dep<dyn Visibility>,
    ) -> Result {
        visibility.narrow(&narrowed).await?;

        let (prefix, actor) = (narrowed.conversation_prefix(), narrowed.memory_actor_id());
        queries::update_public_conversations(&db, &prefix, &actor).await
    }

    #[hook]
    async fn forget_bot(&self, bot: On<BotDeleted>, db: Db) -> Result {
        queries::delete_messages(&db, bot.bot_id).await?;
        queries::delete_bot_facts(&db, bot.bot_id).await
    }
}
