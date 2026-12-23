use tanuki::Result;
use tanuki::db::Db;
use tanuki::error::Failure;
use tanuki::event::{Draft, Emit, Event, EventSink, Occurrence};
use tanuki::events::{HookFailureResolved, HookRetryRequested};
use tanuki::schema::hook::HookRun;
use tanuki::scope::{Dep, Service};
use uuid::Uuid;

use crate::engine::{EventStore, HookRegistry};
use crate::queries::event::PendingHook;
use crate::queries::{checkpoint as checkpoints, event as records};

#[derive(Debug, thiserror::Error, Failure)]
pub enum FailedHookError {
    #[error("This hook failure is no longer open")]
    #[failure(status = NOT_FOUND, name = "FailureNotFoundError")]
    NotFound,
    #[error("This hook cannot be retried. Reconcile any external changes before resolving it.")]
    #[failure(status = CONFLICT, name = "RetryUnavailableError")]
    RetryUnavailable,
}

#[derive(Service)]
pub struct FailedHookService {
    db: Db,
    events: EventSink,
    hooks: Dep<HookRegistry>,
    store: Dep<EventStore>,
}

impl FailedHookService {
    pub async fn list(&self, before: Option<Uuid>, limit: i64) -> Result<Vec<Occurrence>> {
        let failed = records::list_failed_hooks(&self.db, before, limit).await?;
        let log = self.events.log();
        failed.into_iter().map(|record| log.parse(&record.kind, record.payload.0)).collect()
    }

    pub async fn retry(&self, failure_id: Uuid, user_id: Uuid) -> Result<Occurrence> {
        let pending = self.lock(failure_id).await?;
        let hook = self.hooks.resolve(&pending.hook).filter(|hook| !hook.checkpointed);

        if hook.is_none() || pending.operation_id.is_some() {
            return Err(FailedHookError::RetryUnavailable.into());
        }

        let request = HookRetryRequested { failure_id, requested_by: user_id };
        let request = self.record(request.draft(), &pending, failure_id).await?;
        records::update_pending_hook_failure(&self.db, pending.event_id, &pending.hook, None).await?;

        let run = HookRun {
            hook: pending.hook,
            queue: pending.queue,
            partition: pending.partition,
            priority: None,
        };
        self.store.redeliver(&self.db, pending.event_id, &run, request.id()).await?;
        Ok(request)
    }

    pub async fn resolve(&self, failure_id: Uuid, user_id: Uuid) -> Result<Occurrence> {
        let pending = self.lock(failure_id).await?;
        let resolved = HookFailureResolved { failure_id, resolved_by: user_id };
        let resolved = self.record(resolved.draft(), &pending, failure_id).await?;

        if self.hooks.resolve(&pending.hook).is_some_and(|hook| hook.checkpointed) {
            checkpoints::delete_checkpoints(&self.db, pending.event_id).await?;
        }

        records::delete_pending_hook(&self.db, pending.event_id, &pending.hook).await?;
        Ok(resolved)
    }

    async fn record<E: Event>(
        &self,
        mut decision: Draft<E>,
        pending: &PendingHook,
        failure_id: Uuid,
    ) -> Result<Occurrence> {
        decision.envelope.causation_id = Some(failure_id);
        decision.envelope.correlation_id = Some(pending.correlation_id);
        let mut recorded = decision.into_occurrence();
        recorded.envelope = self.events.emit(recorded.clone()).await?;
        Ok(recorded)
    }

    async fn lock(&self, failure_id: Uuid) -> Result<PendingHook> {
        let pending = records::find_failed_hook(&self.db, failure_id).await?;
        Ok(pending.ok_or(FailedHookError::NotFound)?)
    }
}
