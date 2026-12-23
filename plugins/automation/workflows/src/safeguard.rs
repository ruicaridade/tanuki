use tanuki::prelude::*;

use crate::errors::WorkflowError;
use crate::events::WorkflowReviewRequested;
use crate::queries;
use crate::schema::{Maintenance, WorkflowDetail, WorkflowGraph};

#[derive(Service)]
pub struct WorkflowSafeguard {
    db: Db,
    events: EventSink,
    context: Dep<Context>,
}

impl WorkflowSafeguard {
    pub fn is_available(&self) -> bool {
        self.context.registry.handled(WorkflowReviewRequested::NAME)
    }

    pub fn requires_review(&self, graph: &WorkflowGraph) -> Result<bool> {
        let requested = self.events.cause().is_some_and(|cause| cause.is::<BotTurnRequested>());
        let available = self.is_available();

        if graph.runs_code() && !(available && requested) {
            let reason = "A person has to review code before it runs. Save this workflow as a draft and \
                ask an admin to activate it in the dashboard.";
            return Err(WorkflowError::because(reason).into());
        }

        Ok(available && (requested || graph.decisions().next().is_some()))
    }

    pub fn maintenance(&self, delegated: bool) -> Maintenance {
        if delegated && self.is_available() { Maintenance::Automatic } else { Maintenance::Manual }
    }

    pub async fn refuse_repeat(&self, workflow_id: Uuid) -> Result {
        let Some(revision) = queries::find_latest_revision(&self.db, workflow_id).await? else {
            return Ok(());
        };

        if self.events.log().find(&self.db, &review_key(revision.id)).await?.is_some() {
            return Err(WorkflowError::because("Verification already requested for this revision.").into());
        }

        Ok(())
    }

    pub async fn request_review(&self, saved: WorkflowDetail) -> Result<WorkflowDetail> {
        let revision = queries::find_latest_revision(&self.db, saved.subscription.id).await?;
        let revision = revision.ok_or_else(|| {
            WorkflowError::because("Review and save this legacy draft before activating it.")
        })?;
        let request = self.events.cause().and_then(|cause| cause.on::<BotTurnRequested>());

        let review = WorkflowReviewRequested {
            bot_id: revision.bot_id,
            workflow_id: revision.workflow_id,
            revision_id: revision.id,
            authoring_conversation: request.map(|request| request.turn.conversation_key.clone()),
        };
        self.events.emit(review.keyed(review_key(revision.id))).await?;

        Ok(WorkflowDetail {
            verification_pending: true,
            revision_id: Some(revision.id),
            maintenance: self.maintenance(revision.delegated),
            ..saved
        })
    }
}

fn review_key(revision_id: Uuid) -> String {
    format!("{}:{revision_id}", WorkflowReviewRequested::NAME)
}
