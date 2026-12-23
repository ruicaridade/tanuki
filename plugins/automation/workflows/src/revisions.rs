use chrono::{DateTime, Utc};
use tanuki::clock::utc_now;
use tanuki::prelude::*;
use tanuki::queries::subscription as subscriptions;
use tanuki::schema::subscription::{SubscriptionFilter, SubscriptionOrigin};
use tanuki::services::Visibility;

use crate::errors::WorkflowError;
use crate::models::WorkflowRevision;
use crate::queries;
use crate::schema::{Maintenance, Upkeep, WorkflowCreate, WorkflowGraph};

pub const UNTITLED: &str = "Scheduled turn";

#[derive(Clone, Debug)]
pub struct SavedWorkflow {
    pub id: Uuid,
    pub bot_id: Uuid,
    pub user_id: Option<Uuid>,
    pub title: String,
    pub draft: bool,
    pub origin: SubscriptionOrigin,
    pub event_type: String,
    pub filter: SubscriptionFilter,
    pub expires_at: Option<DateTime<Utc>>,
    pub graph: Option<WorkflowGraph>,
    pub revision: Option<WorkflowRevision>,
}

impl SavedWorkflow {
    pub fn expired(&self) -> bool {
        !self.draft && self.expires_at.is_some_and(|expires_at| expires_at <= utc_now())
    }

    pub fn revision_id(&self) -> Option<Uuid> {
        self.revision.as_ref().map(|revision| revision.id)
    }

    pub fn family_id(&self) -> Uuid {
        self.revision.as_ref().map_or(self.id, |revision| revision.family_id)
    }
}

pub struct RevisionCreate<'a> {
    pub workflow_id: Uuid,
    pub bot_id: Uuid,
    pub user_id: Uuid,
    pub plan: &'a WorkflowCreate,
    pub upkeep: &'a Upkeep,
    pub origin: SubscriptionOrigin,
    pub cause: Option<&'a Occurrence>,
}

#[derive(Service)]
pub struct WorkflowRevisions {
    db: Db,
    events: EventSink,
    visibility: Dep<dyn Visibility>,
}

impl WorkflowRevisions {
    pub async fn find(&self, workflow_id: Uuid) -> Result<Option<SavedWorkflow>> {
        let live = subscriptions::find_subscription(&self.db, workflow_id).await?;
        let definition = queries::find_definition(&self.db, workflow_id).await?;
        let revision = queries::find_latest_revision(&self.db, workflow_id).await?;

        let draft = live.is_none();
        let owner = match (&live, &revision) {
            (Some(live), _) => Some((live.bot_id, live.created_by_user_id)),
            (None, Some(revision)) => Some((revision.bot_id, Some(revision.user_id))),
            (None, None) => None,
        };
        let (title, graph, planned) = match definition {
            Some(found) => (found.title, found.graph.map(|graph| graph.0), found.draft),
            None => (UNTITLED.to_owned(), None, None),
        };
        let saved = live.map(|live| live.detail()).or(planned.map(|planned| planned.0.subscription));

        let (Some(saved), Some((bot_id, user_id))) = (saved, owner) else {
            return Ok(None);
        };

        Ok(Some(SavedWorkflow {
            id: workflow_id,
            bot_id,
            user_id,
            title,
            draft,
            origin: saved.origin,
            event_type: saved.event_type,
            filter: saved.filter,
            expires_at: saved.expires_at,
            graph,
            revision,
        }))
    }

    pub async fn find_locked(&self, workflow_id: Uuid) -> Result<Option<SavedWorkflow>> {
        if queries::find_locked_subscription(&self.db, workflow_id).await?.is_none() {
            queries::find_locked_definition(&self.db, workflow_id).await?;
        }

        self.find(workflow_id).await
    }

    pub async fn actor(&self, request: &BotTurnRequested) -> Result<String> {
        self.visibility.settle_actor(&request.turn.conversation_key, &request.memory_actor_id).await
    }

    pub async fn restrict(&self, narrowed: &On<dyn VisibilityNarrowed>) -> Result {
        self.visibility.narrow(narrowed).await?;

        let (prefix, actor) = (narrowed.conversation_prefix(), narrowed.memory_actor_id());
        queries::update_public_revisions(&self.db, &prefix, &actor).await
    }

    pub async fn list_readable(
        &self,
        bot_id: Uuid,
        user_id: Uuid,
        visibility: &[String],
        workflow_id: Option<Uuid>,
    ) -> Result<Vec<Uuid>> {
        queries::list_readable_revisions(&self.db, bot_id, user_id, visibility, workflow_id).await
    }

    pub async fn record(&self, draft: RevisionCreate<'_>) -> Result<WorkflowRevision> {
        let RevisionCreate { workflow_id, bot_id, user_id, plan, upkeep, origin, cause } = draft;
        let replaced = match plan.replaces {
            Some(replaced) => queries::find_latest_revision(&self.db, replaced).await?,
            None => None,
        };

        if upkeep.revision_id.is_some() && upkeep.revision_id != replaced.as_ref().map(|prior| prior.id) {
            return Err(WorkflowError::because("This workflow changed. Reload it before saving.").into());
        }

        let prior = replaced.filter(|prior| prior.user_id == user_id && prior.bot_id == bot_id);
        let family_id = prior.as_ref().map_or(workflow_id, |prior| prior.family_id);
        let was_delegated = prior.as_ref().is_none_or(|prior| prior.delegated);
        let (mut requests, mut visibility, mut conversation_keys) = prior
            .map(|prior| (prior.requests, prior.visibility, prior.conversation_keys))
            .unwrap_or_default();

        if let Some(request) = cause.and_then(|cause| cause.on::<BotTurnRequested>())
            && request.turn.initiator_user_id == Some(user_id)
            && !request.background
        {
            let actor = self.actor(&request).await?;

            if visibility.as_ref().is_none_or(|visibility| *visibility == actor) {
                visibility = Some(actor);
                self.add_requests(&mut requests, &request, user_id).await?;

                if !conversation_keys.contains(&request.turn.conversation_key) {
                    conversation_keys.push(request.turn.conversation_key.clone());
                }
            }
        }

        let mut delegated = origin == SubscriptionOrigin::Bot && !requests.is_empty() && was_delegated;

        if origin == SubscriptionOrigin::User && upkeep.maintenance == Maintenance::Automatic {
            let goal = upkeep.goal();

            if goal.is_empty() {
                return Err(WorkflowError::because("Describe what the bot should maintain.").into());
            }
            if goal != requests.join("\n").trim() {
                requests = vec![goal.to_owned()];
                visibility = None;
                conversation_keys.clear();
            }

            delegated = true;
        }

        let revision = WorkflowRevision {
            id: Uuid::now_v7(),
            workflow_id,
            family_id,
            bot_id,
            user_id,
            visibility,
            conversation_keys,
            requests,
            plan: serde_json::to_string(plan)?,
            delegated,
        };
        queries::create_revision(&self.db, &revision).await?;
        Ok(revision)
    }

    async fn add_requests(
        &self,
        known: &mut Vec<String>,
        request: &On<BotTurnRequested>,
        user_id: Uuid,
    ) -> Result {
        let mut request_ids = queries::list_request_events(&self.db, request, user_id).await?;

        if request_ids.is_empty() {
            request_ids.push(request.id());
        }

        for request_id in request_ids.into_iter().rev() {
            let turn = self.events.get_as::<BotTurnRequested>(request_id).await?;
            let turn = turn.or_else(|| (request_id == request.id()).then(|| request.clone()));
            let Some(turn) = turn.filter(|turn| !turn.background) else {
                continue;
            };
            let Some(source) = self.events.get(turn.turn.origin_event_id).await? else {
                continue;
            };

            let payload = source.payload()?;
            let text = payload.get("text").and_then(|text| text.as_str()).unwrap_or_default();

            if !text.trim().is_empty() && known.iter().all(|request| request != text) {
                known.push(text.to_owned());
            }
        }

        Ok(())
    }
}
