use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Utc};
use dbos::{Client, SendMessage, SendOptions};
use sqlx::query;
use tanuki::clock::utc_now;
use tanuki::db::Db;
use tanuki::event::{EventLog, Occurrence, Payload};
use tanuki::plugin::{PluginError, PluginRegistry};
use tanuki::schema::hook::{ArchivedEvent, HookRun};
use tanuki::{Result, async_trait};
use uuid::Uuid;

use crate::engine::{APPLICATION, HookRegistry, RUN_HOOK, workflow_id};
use crate::hosted::recall;
use crate::queries::event::{self as records, EventRecord};

const ENQUEUE: &str = "SELECT dbos.enqueue_workflow(
    workflow_name => $1,
    queue_name => $2,
    workflow_id => $3,
    positional_args => ARRAY[to_json($4::text), to_json($5::text)],
    queue_partition_key => $6,
    priority => $7,
    delay_until_epoch_ms => $8,
    application_name => $9
)";

pub struct EventStore {
    plugins: Arc<PluginRegistry>,
    hooks: Arc<HookRegistry>,
    client: Client,
}

impl EventStore {
    pub fn new(plugins: Arc<PluginRegistry>, hooks: Arc<HookRegistry>, client: Client) -> Self {
        Self { plugins, hooks, client }
    }

    pub async fn redeliver(&self, db: &Db, event_id: Uuid, run: &HookRun, retry_id: Uuid) -> Result {
        enqueue(db, event_id, run, &workflow_id(retry_id, &run.hook), None).await
    }

    async fn read(&self, db: &Db, record: Option<EventRecord>) -> Result<Option<Occurrence>> {
        let Some(record) = record else {
            return Ok(None);
        };
        let event = self.parse(&record.kind, record.payload.0)?;
        recall(&self.plugins, db, event).await.map(Some)
    }
}

#[async_trait]
impl EventLog for EventStore {
    async fn append(&self, db: &Db, event: Occurrence, delay: Option<Duration>) -> Result {
        let kind = event.kind();

        if self.plugins.kind(kind.name).is_none_or(|known| !std::ptr::eq(known, kind)) {
            return Err(PluginError::registration(format!("unregistered event type {:?}", kind.name)).into());
        }

        let runs = self.hooks.matching(db, &event).await?;
        let kept = !runs.is_empty() || kind.store_unmatched;

        if !kept || !records::create_event(db, &event).await? {
            return Ok(());
        }

        records::create_pending_hooks(db, event.id(), event.envelope.chain_id(), &runs).await?;

        for run in &runs {
            enqueue(db, event.id(), run, &workflow_id(event.id(), &run.hook), delay).await?;
        }

        Ok(())
    }

    async fn get(&self, db: &Db, event_id: Uuid) -> Result<Option<Occurrence>> {
        self.read(db, records::find_event(db, event_id).await?).await
    }

    async fn find(&self, db: &Db, key: &str) -> Result<Option<Occurrence>> {
        self.read(db, records::find_event_for_key(db, key).await?).await
    }

    async fn exists_caused(&self, db: &Db, causation_id: Uuid, names: &[&str]) -> Result<bool> {
        records::exists_caused_event(db, causation_id, names).await
    }

    async fn list_caused(&self, db: &Db, causation_id: Uuid, name: &str) -> Result<Vec<Occurrence>> {
        let mut found = Vec::new();

        for record in records::list_caused_events(db, causation_id, name).await? {
            found.extend(self.read(db, Some(record)).await?);
        }

        Ok(found)
    }

    async fn resume(&self, workflow_id: &str, topic: &str, key: &str) -> Result {
        let message = SendMessage {
            topic: Some(topic),
            idempotency_key: Some(key),
            ..SendMessage::new(workflow_id, &topic)
        };
        Ok(self.client.send_with(message, SendOptions::default()).await.map_err(unexpected)?)
    }

    async fn take_archivable(
        &self,
        db: &Db,
        before: DateTime<Utc>,
        limit: i64,
    ) -> Result<Vec<ArchivedEvent>> {
        records::list_archivable_events(db, before, limit).await
    }

    async fn forget(&self, db: &Db, event_ids: &[Uuid]) -> Result {
        records::delete_events(db, event_ids).await
    }

    fn parse(&self, name: &str, payload: Payload) -> Result<Occurrence> {
        let kind = self
            .plugins
            .kind(name)
            .ok_or_else(|| PluginError::registration(format!("unregistered event type {name:?}")))?;
        Ok(Occurrence::parse(kind, payload)?)
    }
}

async fn enqueue(
    db: &Db,
    event_id: Uuid,
    run: &HookRun,
    workflow_id: &str,
    delay: Option<Duration>,
) -> Result {
    query(ENQUEUE)
        .bind(RUN_HOOK)
        .bind(&run.queue)
        .bind(workflow_id)
        .bind(event_id.to_string())
        .bind(&run.hook)
        .bind(&run.partition)
        .bind(run.priority.map(u32::cast_signed))
        .bind(delay.map(|delay| (utc_now() + delay).timestamp_millis()))
        .bind(APPLICATION)
        .execute(db)
        .await?;
    Ok(())
}

pub(crate) fn unexpected(error: dbos::Error) -> tanuki::error::Unexpected {
    tanuki::error::Unexpected::new(error)
}
