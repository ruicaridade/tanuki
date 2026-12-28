use std::panic::AssertUnwindSafe;
use std::sync::{Arc, Weak};
use std::time::Duration;

use chrono::{DateTime, TimeDelta, Utc};
use dbos::{Config, DBOS, QueueOptions, ScheduledWorkflowInput, ShutdownOptions, StepOptions};
use futures::FutureExt;
use serde::{Deserialize, Serialize};
use tanuki::checkpoints::Journal;
use tanuki::clock::utc_now;
use tanuki::context::Context;
use tanuki::db::Db;
use tanuki::event::{Event, EventSink};
use tanuki::events::{HookFailed, HookRecovered, OperationBlocked, ScheduleFired};
use tanuki::hooks::{Hook, HookContext, HookError, HookWaiting};
use tanuki::queries::control as controls;
use tanuki::scope::Scope;
use tanuki::tracing::{Instrument, continue_from, error, info_span};
use tanuki::{Error, Result};
use uuid::Uuid;

use crate::engine::capacity::{Capacity, Slot};
use crate::engine::registry::queue_of;
use crate::engine::store::unexpected;
use crate::engine::{APPLICATION, FIRE, HookRegistry, PARALLEL, RUN_HOOK, WAIT_LIMIT, workflow_id};
use crate::queries::{checkpoint as checkpoints, event as records};

const POLL_INTERVAL: Duration = Duration::from_millis(500);
const RETRY_DELAYS: [Duration; 3] =
    [Duration::from_secs(10), Duration::from_secs(60), Duration::from_secs(5 * 60)];
const HELD_WORKFLOWS: i32 = 1_000;
const LINK_AFTER: TimeDelta = TimeDelta::minutes(1);

#[derive(Clone)]
struct Attempt {
    number: u32,
    last: bool,
    previous_error: Option<String>,
}

#[derive(Serialize, Deserialize)]
enum Outcome {
    Finished,
    Waiting { topic: String },
    Failed { error: String, retryable: bool },
}

#[derive(Debug, Serialize, Deserialize, thiserror::Error)]
#[error("{0}")]
struct Unrecorded(String);

pub struct Execution {
    context: Arc<Context>,
    hooks: Arc<HookRegistry>,
    capacity: Capacity,
    dbos: DBOS,
}

impl Execution {
    pub async fn start(context: Arc<Context>, hooks: Arc<HookRegistry>) -> Result<Arc<Self>> {
        let settings = &context.settings;
        let capacity = Capacity::new(settings.execution_concurrency);
        let dbos = DBOS::new(Config {
            app_version: Some(APPLICATION.to_owned()),
            scheduler_polling_interval: Some(Duration::from_secs(1)),
            ..Config::new(APPLICATION, &settings.database_url)
        });
        let execution = Arc::new(Self { context, hooks, capacity, dbos });

        execution.register().map_err(unexpected)?;
        execution.dbos.launch().await.map_err(unexpected)?;

        for queue in Capacity::QUEUES {
            let options = QueueOptions {
                worker_concurrency: Some(HELD_WORKFLOWS),
                partition_concurrency: (queue != PARALLEL).then_some(1),
                polling_interval: POLL_INTERVAL,
                ..QueueOptions::default()
            };
            execution
                .dbos
                .register_queue(queue, options, dbos::QueueConflict::AlwaysUpdate)
                .await
                .map_err(unexpected)?;
        }

        Ok(execution)
    }

    pub async fn stop(&self, patience: Duration) {
        self.capacity.close();
        self.dbos.shutdown_with(ShutdownOptions { workflow_completion_timeout: patience }).await;
    }

    fn register(self: &Arc<Self>) -> dbos::Result<()> {
        let running = Arc::downgrade(self);
        self.dbos.register_workflow(RUN_HOOK, move |(event_id, hook): (Uuid, String)| {
            let running = running.clone();
            async move { current(&running)?.run_hook(event_id, &hook).await }
        })?;

        let running = Arc::downgrade(self);
        self.dbos.register_workflow(FIRE, move |due: ScheduledWorkflowInput<String>| {
            let running = running.clone();
            async move { current(&running)?.fire(due.context, due.scheduled_time.into()).await }
        })?;

        Ok(())
    }

    async fn run_hook(&self, event_id: Uuid, name: &str) -> dbos::Result<(), Unrecorded> {
        let mut previous_error = None;

        for (number, delay) in (1..).zip(RETRY_DELAYS.map(Some).into_iter().chain([None])) {
            let attempt = Attempt { number, last: delay.is_none(), previous_error: previous_error.take() };
            let Some((error, retryable)) = self.attempt(event_id, name, &attempt).await? else {
                return Ok(());
            };

            match delay.filter(|_| retryable) {
                Some(delay) => dbos::sleep(delay).await?,
                None => return self.give_up(event_id, name, number, &error).await,
            }

            previous_error = Some(error);
        }

        Ok(())
    }

    async fn attempt(
        &self,
        event_id: Uuid,
        name: &str,
        attempt: &Attempt,
    ) -> dbos::Result<Option<(String, bool)>, Unrecorded> {
        loop {
            let Some(slot) = self.enter(name, event_id).await else {
                let workflow_id = workflow_id(event_id, name);
                return Err(dbos::Error::Interrupted { workflow_id });
            };
            let slot = Arc::new(slot);
            let outcome = dbos::step(name, || async {
                Ok(AssertUnwindSafe(self.perform(event_id, name, attempt, &slot))
                    .catch_unwind()
                    .await
                    .unwrap_or_else(|_| Outcome::Failed { error: "Panic".to_owned(), retryable: true }))
            });

            let outcome = outcome.await;
            drop(slot);

            match outcome? {
                Outcome::Finished => return Ok(None),
                Outcome::Failed { error, retryable } => return Ok(Some((error, retryable))),
                Outcome::Waiting { topic } => {
                    dbos::recv::<serde_json::Value, _>(Some(&topic), WAIT_LIMIT).await?;
                }
            }
        }
    }

    async fn perform(&self, event_id: Uuid, name: &str, attempt: &Attempt, slot: &Arc<Slot>) -> Outcome {
        let hook = self.hooks.resolve(name);
        let db = Db::new(self.context.pool().clone());
        let external_write = hook.as_ref().is_some_and(|hook| hook.external_write);

        let error = match self.run(&db, hook, event_id, name, attempt, slot).await {
            Ok(()) => match db.commit().await {
                Ok(()) => return Outcome::Finished,
                Err(error) => error,
            },
            Err(error) => error,
        };

        if let Some(waiting) = error.find::<HookWaiting>() {
            let topic = waiting.topic.clone();

            match db.commit().await {
                Ok(()) => return Outcome::Waiting { topic },
                Err(error) => return failed(name, event_id, attempt, &error, external_write),
            }
        }

        let released = async {
            db.rollback().await?;

            if error.unwritten() {
                records::release_pending_hook(&db, event_id, name).await?;
                db.commit().await?;
            }

            Ok::<_, Error>(())
        };

        match released.await {
            Ok(()) => failed(name, event_id, attempt, &error, external_write),
            Err(error) => failed(name, event_id, attempt, &error, external_write),
        }
    }

    async fn enter(&self, name: &str, event_id: Uuid) -> Option<Slot> {
        let hook = self.hooks.resolve(name);
        let background = match hook.as_ref().filter(|hook| hook.is_prioritized()) {
            Some(hook) => {
                let db = Db::new(self.context.pool().clone());
                let event = self.context.container.log().get(&db, event_id).await;
                event.ok().flatten().is_some_and(|event| hook.priority(&event).is_some())
            }
            None => false,
        };
        self.capacity.enter(hook.as_ref().map_or(PARALLEL, queue_of), background).await
    }

    async fn run(
        &self,
        db: &Db,
        hook: Option<Hook>,
        event_id: Uuid,
        name: &str,
        attempt: &Attempt,
        slot: &Arc<Slot>,
    ) -> Result {
        let hook =
            hook.ok_or_else(|| HookError::Registration(format!("no hook is registered as {name:?}")))?;

        if records::find_pending_hook(db, event_id, name).await?.is_none() {
            return Ok(());
        }

        let container = &self.context.container;
        let event = container.log().get(db, event_id).await?.ok_or(HookError::MissingEvent(event_id))?;
        let scope = Scope::with(container.clone(), db.clone(), Some(event.clone()));
        let events = scope.events().clone();

        if hook.external_write
            && let Some(bot_id) = event.acting_bot()
            && controls::find_control(db, bot_id).await?.is_some_and(|control| control.paused)
        {
            events.emit(OperationBlocked { bot_id, hook: name.to_owned() }).await?;
            return records::delete_pending_hook(db, event_id, name).await;
        }

        let operation_id = if hook.external_write { Some(reserve(db, event_id, name).await?) } else { None };
        let journal = if hook.checkpointed {
            Some(Arc::new(Journal::load(db.clone(), event_id).await?.holding(slot.clone())))
        } else {
            None
        };
        let span = info_span!(
            "hook",
            otel.name = name,
            otel.kind = "consumer",
            tanuki.event.type = event.name(),
            tanuki.event.id = %event_id,
            tanuki.event.correlation_id = %event.envelope.chain_id(),
            tanuki.hook.attempt = attempt.number,
        );
        let late = attempt.number > 1 || utc_now() - event.envelope.occurred_at > LINK_AFTER;
        continue_from(&span, event.envelope.trace_parent.as_deref(), late);

        let scope = scope.supply(Arc::new(HookContext {
            event: event.clone(),
            events: events.clone(),
            attempt: attempt.number,
            final_attempt: attempt.last,
            operation_id,
            journal,
        }));
        hook.run(event, scope).instrument(span).await?;

        if let Some(error) = &attempt.previous_error {
            let recovered = HookRecovered {
                event_id,
                hook: name.to_owned(),
                attempts: attempt.number,
                error: error.clone(),
            };
            events.emit(recovered).await?;
        }

        if hook.checkpointed {
            checkpoints::delete_checkpoints(db, event_id).await?;
        }

        records::delete_pending_hook(db, event_id, name).await
    }

    async fn give_up(
        &self,
        event_id: Uuid,
        name: &str,
        attempts: u32,
        error: &str,
    ) -> dbos::Result<(), Unrecorded> {
        let persistent = StepOptions { max_attempts: 10, ..StepOptions::default() };

        dbos::step_with("tanuki.fail", persistent, || async {
            let reported = self.report_failure(event_id, name, attempts, error).await;
            Ok(reported.map_err(|error| Unrecorded(format!("{error:?}")))?)
        })
        .await
    }

    async fn report_failure(&self, event_id: Uuid, name: &str, attempts: u32, error: &str) -> Result {
        let db = Db::new(self.context.pool().clone());
        let pending = records::find_pending_hook(&db, event_id, name).await?;

        if pending.as_ref().is_some_and(|pending| pending.failure_id.is_some()) {
            return Ok(());
        }

        let log = self.context.container.log();
        let mut operation_id = pending.and_then(|pending| pending.operation_id);
        let mut operation = operation_id.map(|_| name.to_owned());

        if self.hooks.resolve(name).is_some_and(|hook| hook.checkpointed)
            && let Some(uncertain) = checkpoints::find_uncertain_checkpoint(&db, event_id).await?
        {
            operation = Some(uncertain.step);
            operation_id = uncertain.operation_id;
        }

        let delivery = dbos::workflow_id().unwrap_or_else(|| workflow_id(event_id, name));
        let failure = HookFailed {
            event_id,
            hook: name.to_owned(),
            attempts,
            error: error.to_owned(),
            operation,
            operation_id,
        };
        let failure = failure.keyed(format!("{}:{delivery}", HookFailed::NAME));
        let cause = log.get(&db, event_id).await?;
        let reported = EventSink::new(db.clone(), log.clone(), cause).emit(failure).await?;

        records::update_pending_hook_failure(&db, event_id, name, Some(reported.id)).await?;
        db.commit().await
    }

    async fn fire(&self, name: String, at: DateTime<Utc>) -> dbos::Result<(), Unrecorded> {
        let persistent = StepOptions { max_attempts: 10, ..StepOptions::default() };

        dbos::step_with(FIRE, persistent, || async {
            let fired = ScheduleFired { name: name.clone(), at };
            let key = format!("{}:{name}:{}", ScheduleFired::NAME, at.to_rfc3339());
            let scope = Scope::open(self.context.container.clone(), None);
            let recorded = async {
                scope.events().emit(fired.keyed(key)).await?;
                scope.db().commit().await
            };
            Ok(recorded.await.map_err(|error| Unrecorded(format!("{error:?}")))?)
        })
        .await
    }
}

async fn reserve(db: &Db, event_id: Uuid, hook: &str) -> Result<Uuid> {
    let operation_id = Uuid::new_v4();

    if !records::reserve_pending_hook(db, event_id, hook, operation_id).await? {
        return Err(HookError::Uncertain(hook.to_owned()).into());
    }

    db.commit().await?;
    Ok(operation_id)
}

fn failed(name: &str, event_id: Uuid, attempt: &Attempt, error: &Error, external_write: bool) -> Outcome {
    error!(hook = name, event = %event_id, attempt = attempt.number, ?error, "hook failed");

    Outcome::Failed {
        error: error.name().to_owned(),
        retryable: !error.permanent() && (!external_write || error.unwritten()),
    }
}

fn current<E: dbos::DurableError>(running: &Weak<Execution>) -> dbos::Result<Arc<Execution>, E> {
    running.upgrade().ok_or_else(|| dbos::Error::NotLaunched { operation: "run a hook".into() })
}
