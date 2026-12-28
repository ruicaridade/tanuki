use std::any::TypeId;
use std::sync::Arc;

use serde_json::Value;
use tanuki::event::{Body, Envelope, EventSchema, Facet};
use tanuki::prelude::*;
use tanuki::protocol::PluginEvent;
use tanuki::schema::JsonObject;
use tanuki::schema::workflow::WorkflowResult;

use crate::hosted::fields::Fields;
use crate::hosted::manifest::EventManifest;

const BOT: &str = "bot_id";
const CONNECTION: &str = "connection_id";
const SUMMARIES: [&str; 2] = ["text", "url"];

struct HostedEvent {
    bot_id: Uuid,
    fields: JsonObject,
}

pub struct HostedKind {
    pub kind: &'static Kind,
    fields: Fields,
}

impl HostedKind {
    pub fn occurrence(
        &self,
        event: PluginEvent,
        bot_id: Uuid,
        connection_id: Option<Uuid>,
    ) -> Result<Occurrence> {
        let mut fields = event.data;
        let known = [(BOT, Some(bot_id)), (CONNECTION, connection_id)];

        for (name, id) in known.into_iter().filter(|(name, _)| self.fields.has(name)) {
            if let Some(id) = id {
                fields.insert(name.to_owned(), id.to_string().into());
            }
        }

        self.fields.check(&fields)?;

        let mut occurrence = Occurrence::parse(self.kind, fields)?;
        occurrence.envelope = Envelope { key: event.key, ..Envelope::default() };
        Ok(occurrence)
    }
}

pub fn declare(plugin: &str, event: &EventManifest, receipt: bool) -> Result<HostedKind, String> {
    let name = &event.event_type;
    let fields = Fields::new(&event.schema).map_err(|reason| format!("{name}: {reason}"))?;

    if !name.starts_with(&format!("{plugin}.")) {
        return Err(format!("the event {name:?} must start with {plugin}."));
    }

    if let Some(taken) = envelope_fields().into_iter().find(|taken| fields.has(taken)) {
        return Err(format!("{name}: every event already has a field {taken:?}"));
    }

    if let Some(missing) = event.trigger_fields.iter().find(|field| !fields.has(field)) {
        return Err(format!("{name}: the trigger field {missing:?} isn't in the schema"));
    }

    if receipt && !fields.has(BOT) {
        return Err(format!("{name}: a receipt needs a field {BOT:?}"));
    }

    let mut facets = Vec::new();

    if fields.has(BOT) {
        facets.push(Facet {
            id: || TypeId::of::<dyn BotEvent>(),
            view: |body| {
                let event: Arc<dyn BotEvent> = hosted(body);
                Arc::new(event)
            },
        });
    }

    if receipt {
        facets.push(Facet {
            id: || TypeId::of::<dyn WorkflowReceipt>(),
            view: |body| {
                let event: Arc<dyn WorkflowReceipt> = hosted(body);
                Arc::new(event)
            },
        });
    }

    let trigger_fields: Vec<&'static str> =
        event.trigger_fields.iter().map(|field| &*Box::leak(field.clone().into_boxed_str())).collect();
    let kind = Kind {
        name: Box::leak(name.clone().into_boxed_str()),
        crate_name: env!("CARGO_CRATE_NAME"),
        type_id: || TypeId::of::<HostedEvent>(),
        trigger_fields: Vec::leak(trigger_fields),
        activity: false,
        background: false,
        store_unmatched: true,
        counts_as_hop: true,
        starts_workflows: event.starts_workflows,
        upgrade: None,
        parse: &read,
        dump: |body| Ok(Value::Object(hosted(body.clone()).fields.clone())),
        schema: EventSchema::Given(event.schema.clone()),
        facets: Vec::leak(facets),
    };

    Ok(HostedKind { kind: Box::leak(Box::new(kind)), fields })
}

fn read(payload: Value) -> serde_json::Result<Body> {
    let mut fields: JsonObject = serde_json::from_value(payload)?;

    for name in envelope_fields() {
        fields.remove(name);
    }

    let bot_id = match fields.get(BOT) {
        Some(id) => serde_json::from_value(id.clone())?,
        None => Uuid::nil(),
    };
    Ok(Arc::new(HostedEvent { bot_id, fields }))
}

fn hosted(body: Body) -> Arc<HostedEvent> {
    body.downcast().unwrap_or_else(|_| unreachable!("a hosted event holds its fields"))
}

fn envelope_fields() -> [&'static str; 9] {
    [
        "id",
        "key",
        "occurred_at",
        "causation_id",
        "correlation_id",
        "trace_parent",
        "hops",
        "isolated",
        "subscription_ids",
    ]
}

impl BotEvent for HostedEvent {
    fn bot_id(&self) -> Uuid {
        self.bot_id
    }
}

impl WorkflowReceipt for HostedEvent {
    fn workflow_result(&self) -> Result<WorkflowResult> {
        let text = SUMMARIES.iter().find_map(|field| self.fields.get(*field)?.as_str());
        let mut data = self.fields.clone();
        data.remove(BOT);
        data.remove(CONNECTION);

        Ok(WorkflowResult { data: data.into(), ..WorkflowResult::text(text.unwrap_or_default()) })
    }
}
