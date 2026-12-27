mod errors;
mod events;
mod models;
mod queries;
mod schema;
mod service;
mod tools;

use tanuki::prelude::*;
use tanuki::services::Visibility;

use crate::schema::ObservationSource;
use crate::service::OutcomeService;
use crate::tools::OutcomeTool;

static MIGRATIONS: Migrator = sqlx::migrate!();

#[plugin("outcomes", built_in)]
#[derive(Default)]
pub struct Outcomes;

#[async_trait]
impl Plugin for Outcomes {
    fn permissions(&self) -> Vec<ToolPermission> {
        OutcomeTool::permissions()
    }

    fn migrations(&self) -> Option<&'static Migrator> {
        Some(&MIGRATIONS)
    }

    async fn turn(&self, scope: &Scope, _context: &ToolContext) -> Result<PluginTurn> {
        let outcomes = scope.get::<OutcomeService>().await?;
        Ok(PluginTurn::default().tool(Arc::new(OutcomeTool::new(outcomes))))
    }
}

#[hooks]
impl Outcomes {
    #[hook(silent_failure)]
    async fn reaction(&self, reaction: On<dyn ReplyReaction>, outcomes: Dep<OutcomeService>) -> Result {
        let change = if reaction.added() { "added" } else { "removed" };
        let text = format!("Reply reaction {change} {}", reaction.emoji());
        let (bot_id, request_id) = (reaction.bot_id(), reaction.request_id());

        outcomes.observe(ObservationSource::Human, reaction.id(), bot_id, request_id, text).await
    }

    #[hook(silent_failure)]
    async fn receipt(
        &self,
        receipt: On<dyn WorkflowReceipt>,
        events: EventSink,
        outcomes: Dep<OutcomeService>,
    ) -> Result {
        let Some(request) = find_turn(&receipt, &events).await? else {
            return Ok(());
        };

        if request.turn.bot_id != receipt.bot_id() {
            return Ok(());
        }

        let text = format!("Integration reported {}", receipt.occurrence().name());
        let source = ObservationSource::Integration;
        outcomes.observe(source, receipt.id(), receipt.bot_id(), request.id(), text).await
    }

    #[hook]
    async fn restrict_expectations(
        &self,
        narrowed: On<dyn VisibilityNarrowed>,
        db: Db,
        visibility: Dep<dyn Visibility>,
    ) -> Result {
        visibility.narrow(&narrowed).await?;

        let (prefix, actor) = (narrowed.conversation_prefix(), narrowed.memory_actor_id());
        queries::update_public_expectations(&db, &prefix, &actor).await
    }

    #[hook]
    async fn forget(&self, bot: On<BotDeleted>, db: Db) -> Result {
        queries::delete_expectations(&db, bot.bot_id).await
    }
}

async fn find_turn(
    receipt: &On<dyn WorkflowReceipt>,
    events: &EventSink,
) -> Result<Option<On<BotTurnRequested>>> {
    let Some(cause) = receipt.envelope().causation_id else {
        return Ok(None);
    };
    let Some(parent) = events.get(cause).await? else {
        return Ok(None);
    };

    match (parent.on(), parent.envelope.causation_id) {
        (None, Some(cause)) => events.get_as(cause).await,
        (turn, _) => Ok(turn),
    }
}
