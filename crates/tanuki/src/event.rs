use std::any::{Any, TypeId};
use std::collections::BTreeSet;
use std::ops::Deref;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use uuid::Uuid;

use crate::clock::utc_now;
use crate::db::Db;
use crate::error::Result;
use crate::events::{BotEvent, Conversational, WriteRequested};
use crate::schema::hook::ArchivedEvent;
use crate::tracing::current_trace_parent;

pub use tanuki_macros::event;

pub type Body = Arc<dyn Any + Send + Sync>;
pub type Payload = Map<String, Value>;
pub type ParseBody = dyn Fn(Value) -> serde_json::Result<Body> + Send + Sync;

pub trait Event: Serialize + DeserializeOwned + JsonSchema + Clone + Send + Sync + 'static {
    const NAME: &'static str;

    fn kind() -> &'static Kind;

    fn draft(self) -> Draft<Self> {
        Draft { envelope: Envelope::default(), body: self }
    }

    fn keyed(self, key: impl Into<String>) -> Draft<Self> {
        self.draft().keyed(key)
    }

    fn caused_by(self, cause: &Envelope) -> Draft<Self> {
        self.draft().caused_by(cause)
    }
}

pub struct Facet {
    pub id: fn() -> TypeId,
    pub view: fn(Body) -> Body,
}

pub enum EventSchema {
    Of(fn() -> Value),
    Given(Value),
}

pub struct Kind {
    pub name: &'static str,
    pub crate_name: &'static str,
    pub type_id: fn() -> TypeId,
    pub trigger_fields: &'static [&'static str],
    pub activity: bool,
    pub background: bool,
    pub store_unmatched: bool,
    pub counts_as_hop: bool,
    pub starts_workflows: bool,
    pub upgrade: Option<fn(Payload) -> Payload>,
    pub parse: &'static ParseBody,
    pub dump: fn(&Body) -> serde_json::Result<Value>,
    pub schema: EventSchema,
    pub facets: &'static [Facet],
}

impl Kind {
    pub fn is<T: ?Sized + 'static>(&self) -> bool {
        self.facets.iter().any(|facet| (facet.id)() == TypeId::of::<T>())
    }

    pub fn schema(&self) -> Value {
        match &self.schema {
            EventSchema::Of(schema) => schema(),
            EventSchema::Given(schema) => schema.clone(),
        }
    }

    pub fn fields(&self) -> Vec<String> {
        let schema = self.schema();
        let properties = schema.get("properties").and_then(Value::as_object);
        properties.map(|fields| fields.keys().cloned().collect()).unwrap_or_default()
    }
}

pub struct Registered(pub &'static Kind);

inventory::collect!(Registered);

pub fn parse_body<E: Event>(payload: Value) -> serde_json::Result<Body> {
    Ok(Arc::new(serde_json::from_value::<E>(payload)?))
}

pub fn dump_body<E: Event>(body: &Body) -> serde_json::Result<Value> {
    serde_json::to_value(&*downcast::<E>(body.clone()))
}

pub fn schema_of<E: Event>() -> Value {
    crate::schema::json_schema::<E>()
}

pub fn downcast<E: Event>(body: Body) -> Arc<E> {
    body.downcast().unwrap_or_else(|_| unreachable!("{} holds another event", E::NAME))
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Envelope {
    #[serde(default = "Uuid::now_v7")]
    pub id: Uuid,
    #[serde(default)]
    pub key: Option<String>,
    #[serde(default = "utc_now")]
    pub occurred_at: DateTime<Utc>,
    #[serde(default)]
    pub causation_id: Option<Uuid>,
    #[serde(default)]
    pub correlation_id: Option<Uuid>,
    #[serde(default)]
    pub trace_parent: Option<String>,
    #[serde(default)]
    pub hops: u32,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub isolated: bool,
    #[serde(default, rename = "subscription_ids", skip_serializing_if = "Option::is_none")]
    pub subscriptions: Option<BTreeSet<Uuid>>,
}

impl Default for Envelope {
    fn default() -> Self {
        Self {
            id: Uuid::now_v7(),
            key: None,
            occurred_at: utc_now(),
            causation_id: None,
            correlation_id: None,
            trace_parent: None,
            hops: 0,
            isolated: false,
            subscriptions: None,
        }
    }
}

impl Envelope {
    pub fn chain_id(&self) -> Uuid {
        self.correlation_id.unwrap_or(self.id)
    }
}

#[derive(Clone, Debug)]
pub struct Draft<E> {
    pub envelope: Envelope,
    pub body: E,
}

impl<E> Draft<E> {
    pub fn keyed(mut self, key: impl Into<String>) -> Self {
        self.envelope.key = Some(key.into());
        self
    }

    pub fn identified(mut self, id: Uuid) -> Self {
        self.envelope.id = id;
        self
    }

    pub fn occurred_at(mut self, moment: DateTime<Utc>) -> Self {
        self.envelope.occurred_at = moment;
        self
    }

    pub fn caused_by(mut self, cause: &Envelope) -> Self {
        self.envelope.causation_id = Some(cause.id);
        self.envelope.correlation_id = Some(cause.chain_id());
        self
    }

    pub fn correlated(mut self, chain_id: Uuid) -> Self {
        self.envelope.correlation_id = Some(chain_id);
        self
    }

    pub fn hops(mut self, hops: u32) -> Self {
        self.envelope.hops = hops;
        self
    }

    pub fn isolated(mut self) -> Self {
        self.envelope.isolated = true;
        self
    }

    pub fn only_for(mut self, subscriptions: impl IntoIterator<Item = Uuid>) -> Self {
        self.envelope.subscriptions = Some(subscriptions.into_iter().collect());
        self
    }
}

pub trait Emit: Send {
    fn into_occurrence(self) -> Occurrence;
}

impl<E: Event> Emit for E {
    fn into_occurrence(self) -> Occurrence {
        self.draft().into_occurrence()
    }
}

impl<E: Event> Emit for Draft<E> {
    fn into_occurrence(self) -> Occurrence {
        Occurrence { envelope: self.envelope, kind: E::kind(), body: Arc::new(self.body) }
    }
}

impl Emit for Occurrence {
    fn into_occurrence(self) -> Occurrence {
        self
    }
}

#[derive(Clone)]
pub struct Occurrence {
    pub envelope: Envelope,
    kind: &'static Kind,
    body: Body,
}

impl Occurrence {
    pub fn parse(kind: &'static Kind, mut payload: Payload) -> serde_json::Result<Self> {
        if let Some(upgrade) = kind.upgrade {
            payload = upgrade(payload);
        }

        let payload = Value::Object(payload);
        Ok(Self { envelope: Envelope::deserialize(&payload)?, kind, body: (kind.parse)(payload)? })
    }

    pub fn payload(&self) -> serde_json::Result<Payload> {
        let (Value::Object(mut payload), Value::Object(body)) =
            (serde_json::to_value(&self.envelope)?, (self.kind.dump)(&self.body)?)
        else {
            unreachable!("events are structs with named fields");
        };

        payload.extend(body);
        Ok(payload)
    }

    pub fn kind(&self) -> &'static Kind {
        self.kind
    }

    pub fn name(&self) -> &'static str {
        self.kind.name
    }

    pub fn body(&self) -> &Body {
        &self.body
    }

    pub fn with_body(self, body: Body) -> Self {
        Self { body, ..self }
    }

    pub fn id(&self) -> Uuid {
        self.envelope.id
    }

    pub fn dedupe_key(&self) -> String {
        self.envelope.key.clone().unwrap_or_else(|| format!("{}:{}", self.name(), self.envelope.id))
    }

    pub fn on<T: ?Sized + Send + Sync + 'static>(&self) -> Option<On<T>> {
        let facet = self.kind.facets.iter().find(|facet| (facet.id)() == TypeId::of::<T>())?;
        let view = (facet.view)(self.body.clone());
        let body = view.downcast_ref::<Arc<T>>()?.clone();
        Some(On { occurrence: self.clone(), body })
    }

    pub fn is<T: ?Sized + 'static>(&self) -> bool {
        self.kind.is::<T>()
    }

    pub fn acting_bot(&self) -> Option<Uuid> {
        self.on::<dyn BotEvent>()
            .map(|event| event.bot_id())
            .or_else(|| self.on::<dyn WriteRequested>().map(|event| event.binding().bot_id))
    }

    pub fn starts_turn(&self) -> bool {
        self.on::<dyn Conversational>().is_some_and(|event| event.starts_turn())
    }
}

impl std::fmt::Debug for Occurrence {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}:{}", self.name(), self.envelope.id)
    }
}

pub struct On<T: ?Sized> {
    occurrence: Occurrence,
    body: Arc<T>,
}

impl<T: ?Sized> On<T> {
    pub fn id(&self) -> Uuid {
        self.occurrence.envelope.id
    }

    pub fn chain_id(&self) -> Uuid {
        self.occurrence.envelope.chain_id()
    }

    pub fn occurred_at(&self) -> DateTime<Utc> {
        self.occurrence.envelope.occurred_at
    }

    pub fn envelope(&self) -> &Envelope {
        &self.occurrence.envelope
    }

    pub fn occurrence(&self) -> &Occurrence {
        &self.occurrence
    }

    pub fn body(&self) -> &Arc<T> {
        &self.body
    }
}

impl<T: ?Sized> Clone for On<T> {
    fn clone(&self) -> Self {
        Self { occurrence: self.occurrence.clone(), body: self.body.clone() }
    }
}

impl<T: ?Sized> Deref for On<T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.body
    }
}

#[async_trait]
pub trait EventLog: Send + Sync {
    async fn append(&self, db: &Db, event: Occurrence, delay: Option<Duration>) -> Result;

    async fn get(&self, db: &Db, event_id: Uuid) -> Result<Option<Occurrence>>;

    async fn find(&self, db: &Db, key: &str) -> Result<Option<Occurrence>>;

    async fn exists_caused(&self, db: &Db, causation_id: Uuid, names: &[&str]) -> Result<bool>;

    async fn list_caused(&self, db: &Db, causation_id: Uuid, name: &str) -> Result<Vec<Occurrence>>;

    async fn resume(&self, workflow_id: &str, topic: &str, key: &str) -> Result;

    async fn take_archivable(&self, db: &Db, before: DateTime<Utc>, limit: i64)
    -> Result<Vec<ArchivedEvent>>;

    async fn forget(&self, db: &Db, event_ids: &[Uuid]) -> Result;

    fn parse(&self, name: &str, payload: Payload) -> Result<Occurrence>;
}

#[derive(Clone)]
pub struct EventSink {
    db: Db,
    log: Arc<dyn EventLog>,
    cause: Option<Occurrence>,
}

impl EventSink {
    pub fn new(db: Db, log: Arc<dyn EventLog>, cause: Option<Occurrence>) -> Self {
        Self { db, log, cause }
    }

    pub fn db(&self) -> &Db {
        &self.db
    }

    pub fn log(&self) -> &Arc<dyn EventLog> {
        &self.log
    }

    pub fn cause(&self) -> Option<&Occurrence> {
        self.cause.as_ref()
    }

    pub async fn emit(&self, event: impl Emit) -> Result<Envelope> {
        self.append(event.into_occurrence(), None).await
    }

    pub async fn emit_after(&self, delay: Duration, event: impl Emit) -> Result<Envelope> {
        self.append(event.into_occurrence(), Some(delay)).await
    }

    pub async fn get(&self, event_id: Uuid) -> Result<Option<Occurrence>> {
        self.log.get(&self.db, event_id).await
    }

    pub async fn get_as<T: ?Sized + Send + Sync + 'static>(&self, event_id: Uuid) -> Result<Option<On<T>>> {
        Ok(self.get(event_id).await?.and_then(|event| event.on()))
    }

    pub async fn exists_caused(&self, causation_id: Uuid, names: &[&str]) -> Result<bool> {
        self.log.exists_caused(&self.db, causation_id, names).await
    }

    pub async fn list_caused<E: Event>(&self, causation_id: Uuid) -> Result<Vec<On<E>>> {
        let caused = self.log.list_caused(&self.db, causation_id, E::NAME).await?;
        Ok(caused.iter().filter_map(Occurrence::on).collect())
    }

    async fn append(&self, mut event: Occurrence, delay: Option<Duration>) -> Result<Envelope> {
        let envelope = &mut event.envelope;
        envelope.trace_parent = envelope.trace_parent.take().or_else(current_trace_parent);

        if let Some(cause) = &self.cause {
            envelope.causation_id.get_or_insert(cause.envelope.id);
            envelope.correlation_id.get_or_insert(cause.envelope.chain_id());
            envelope.hops = envelope.hops.max(cause.envelope.hops);
        }

        let envelope = envelope.clone();
        self.log.append(&self.db, event, delay).await?;
        Ok(envelope)
    }
}
