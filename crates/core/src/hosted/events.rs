use std::any::TypeId;
use std::ops::RangeInclusive;
use std::sync::Arc;

use chrono::Datelike;
use serde::Deserialize;
use serde::de::Error as _;
use serde_json::{Value, to_value};
use tanuki::clock::utc_now;
use tanuki::db::{storable_fields, storable_json};
use tanuki::event::{Body, Envelope, EventSchema, Facet};
use tanuki::memory::{PUBLIC_MEMORY_ACTOR, private_memory_actor};
use tanuki::prelude::*;
use tanuki::protocol::{PluginConversation, PluginEvent, PluginOccurrence};
use tanuki::schema::connection::BotConnectionVersion;
use tanuki::schema::workflow::WorkflowResult;
use tanuki::schema::{JsonObject, parse};

use crate::hosted::fields::Fields;
use crate::hosted::manifest::EventManifest;
use crate::hosted::template::Template;

const BOT: &str = "bot_id";
const CONNECTION: &str = "connection_id";
const BINDING: &str = "binding";
const MESSAGE: &str = "message";
const USER: &str = "user_id";
const CONVERSATION: &str = "$conversation";
const RESULT: &str = "$result";
const REACTION: [&str; 5] = [BOT, "request_id", "actor_id", "emoji", "added"];
const SUMMARIES: [&str; 2] = ["text", "url"];
const PRIVATE: &str = "private-";
const HASH_LENGTH: usize = 64;
const LONGEST_KEY: usize = 2000;
const YEARS: RangeInclusive<i32> = 1..=9999;
const LONGEST_DELAY: u64 = 10 * 366 * 24 * 60 * 60;

#[derive(Debug, thiserror::Error, Failure)]
#[error("{event_type} can't be recorded: {reason}")]
#[failure(permanent, name = "PluginEventError")]
pub struct EventRefused {
    event_type: String,
    reason: String,
}

impl EventRefused {
    pub fn new(event_type: &str, reason: impl Into<String>) -> Self {
        Self { event_type: event_type.to_owned(), reason: reason.into() }
    }
}

struct Traits {
    plugin: &'static str,
    narrows: Option<Narrowing>,
    receipt_text: Option<String>,
    reaction: bool,
    signal: bool,
    personal: bool,
    requests_write: bool,
}

struct Narrowing {
    prefix: Template,
    actor: Template,
}

#[derive(Deserialize)]
struct Reaction {
    request_id: Uuid,
    actor_id: String,
    emoji: String,
    added: bool,
}

pub struct HostedEvent {
    traits: &'static Traits,
    id: Uuid,
    bot_id: Uuid,
    user_id: Uuid,
    fields: JsonObject,
    message: String,
    binding: Option<BotConnectionVersion>,
    reaction: Option<Reaction>,
    conversation: Option<PluginConversation>,
    result: Option<WorkflowResult>,
}

impl HostedEvent {
    pub fn conversation(&self) -> Option<&PluginConversation> {
        self.conversation.as_ref()
    }
}

pub struct HostedKind {
    pub kind: &'static Kind,
    pub signal: bool,
    pub needs: Option<String>,
    fields: Fields,
    traits: &'static Traits,
}

#[derive(Clone, Copy, Default)]
pub struct About {
    pub bot_id: Option<Uuid>,
    pub connection_id: Option<Uuid>,
}

pub struct Role<'a> {
    pub receipt: bool,
    pub receipt_text: Option<&'a str>,
}

impl HostedKind {
    pub fn occurrence(&self, event: PluginEvent, about: About) -> Result<Occurrence> {
        let refused = |reason: String| EventRefused::new(self.kind.name, reason);
        let conversational = self.kind.is::<dyn Conversational>();
        check_envelope(&event).map_err(refused)?;
        let mut fields = storable_fields(event.data);
        fields.retain(|name, _| ![CONVERSATION, RESULT].contains(&name.as_str()));
        let named =
            [(BOT, event.bot_id, about.bot_id), (CONNECTION, event.connection_id, about.connection_id)];

        for (name, given, known) in named.into_iter().filter(|(name, ..)| self.fields.has(name)) {
            let known = known.filter(|_| fields.get(name).is_none_or(Value::is_null));

            if let Some(id) = given.or(known) {
                fields.insert(name.to_owned(), id.to_string().into());
            }
        }

        self.fields.check(&fields).map_err(|error| refused(error.to_string()))?;

        if let Some(narrows) = &self.traits.narrows
            && !(narrows.prefix.fits(&fields) && narrows.actor.fits(&fields))
        {
            return Err(refused("it doesn't say which conversations turned private".to_owned()).into());
        }

        match &event.conversation {
            Some(conversation) if conversational => {
                check_conversation(self.traits.plugin, conversation).map_err(refused)?;
                fields.insert(CONVERSATION.to_owned(), storable_json(to_value(conversation)?));
            }
            Some(_) => {
                return Err(refused("only a conversational event has a conversation".to_owned()).into());
            }
            None if conversational => {
                return Err(refused("a conversational event needs its conversation".to_owned()).into());
            }
            None => {}
        }

        if let Some(result) = event.result {
            let result: WorkflowResult = parse(result).map_err(|error| refused(error.to_string()))?;
            fields.insert(RESULT.to_owned(), storable_json(to_value(result)?));
        }

        let envelope = Envelope {
            key: event.key,
            occurred_at: event.occurred_at.unwrap_or_else(utc_now),
            subscriptions: event.subscription_ids,
            ..Envelope::default()
        };
        let mut occurrence =
            Occurrence::parse(self.kind, fields).map_err(|error| refused(error.to_string()))?;
        occurrence.envelope = envelope;
        Ok(occurrence)
    }
}

pub fn describe(event: &Occurrence) -> Result<PluginOccurrence> {
    let envelope = &event.envelope;
    let data = match event.on::<HostedEvent>() {
        Some(hosted) => hosted.fields.clone(),
        None => without_envelope(event.payload()?),
    };

    Ok(PluginOccurrence {
        id: envelope.id,
        event_type: event.name().to_owned(),
        key: envelope.key.clone(),
        occurred_at: envelope.occurred_at,
        causation_id: envelope.causation_id,
        correlation_id: envelope.correlation_id,
        subscription_ids: envelope.subscriptions.clone(),
        data,
    })
}

pub fn with_conversation(event: Occurrence, conversation: PluginConversation) -> Result<Occurrence> {
    let refused = |reason: String| EventRefused::new(event.name(), reason);
    let Some(hosted) = event.on::<HostedEvent>() else {
        return Ok(event);
    };

    check_conversation(hosted.traits.plugin, &conversation).map_err(refused)?;
    let mut payload = event.payload()?;
    payload.insert(CONVERSATION.to_owned(), to_value(conversation)?);
    Ok(Occurrence::parse(event.kind(), payload)?)
}

pub fn declare(plugin: &'static str, event: &EventManifest, role: &Role<'_>) -> Result<HostedKind, String> {
    let name = &event.event_type;
    let wrong = |reason: String| Err(format!("{name}: {reason}"));
    let fields = Fields::new(&event.schema).map_err(|reason| format!("{name}: {reason}"))?;
    let has_all = |wanted: &[&str]| wanted.iter().all(|field| fields.has(field));

    if !name.starts_with(&format!("{plugin}.")) {
        return Err(format!("the event {name:?} must start with {plugin}."));
    }

    if let Some(taken) = envelope_fields().into_iter().find(|taken| fields.has(taken)) {
        return wrong(format!("every event already has a field {taken:?}"));
    }

    if let Some(missing) = event.trigger_fields.iter().find(|field| !fields.describes(field)) {
        return wrong(format!("the trigger field {missing:?} isn't in the schema"));
    }

    if role.receipt && !fields.has(BOT) {
        return wrong(format!("a receipt needs a field {BOT:?}"));
    }

    if event.reaction && !has_all(&REACTION) {
        return wrong(format!("a reaction needs the fields {}", REACTION.join(", ")));
    }

    if event.personal && !fields.has(USER) {
        return wrong(format!("a personal event needs a field {USER:?}"));
    }

    if event.signal && !has_all(&[BOT, MESSAGE, BINDING]) {
        return wrong(format!("a signal needs the fields {BOT}, {MESSAGE} and {BINDING}"));
    }

    let narrows = match &event.narrows {
        Some(narrows) => {
            let prefix = Template::parse(&narrows.conversation_prefix)?;
            let actor = Template::parse(&narrows.memory_actor_id)?;

            if let Some(missing) =
                prefix.fields().chain(actor.fields()).find(|field| !fields.describes(field))
            {
                return wrong(format!("{missing:?} in narrows isn't in the schema"));
            }

            if !prefix.begins_with(&format!("{plugin}:"))
                || !actor.begins_with(&format!("{PRIVATE}{plugin}-"))
            {
                return wrong(format!("it can only narrow {plugin}: to {PRIVATE}{plugin}-"));
            }

            Some(Narrowing { prefix, actor })
        }
        None => None,
    };

    let bound = fields.has(BINDING) && !event.signal;
    let traits: &'static Traits = Box::leak(Box::new(Traits {
        plugin,
        narrows,
        receipt_text: role.receipt_text.map(str::to_owned),
        reaction: event.reaction,
        signal: event.signal,
        personal: event.personal,
        requests_write: bound && !fields.has(BOT),
    }));
    let trigger_fields: Vec<&'static str> =
        event.trigger_fields.iter().map(|field| &*Box::leak(field.clone().into_boxed_str())).collect();
    let facets = facets(traits, fields.has(BOT), event.conversational, role.receipt);

    let kind = Kind {
        name: Box::leak(name.clone().into_boxed_str()),
        crate_name: env!("CARGO_CRATE_NAME"),
        type_id: || TypeId::of::<HostedEvent>(),
        trigger_fields: Vec::leak(trigger_fields),
        activity: event.activity,
        background: false,
        store_unmatched: event.store_unmatched,
        counts_as_hop: true,
        starts_workflows: event.starts_workflows,
        upgrade: None,
        parse: Box::leak(Box::new(move |payload| read(traits, payload))),
        dump: |body| dump(&hosted(body.clone())),
        schema: EventSchema::Given(fields.schema.clone()),
        facets: Vec::leak(facets),
    };

    Ok(HostedKind {
        kind: Box::leak(Box::new(kind)),
        signal: event.signal,
        needs: event.needs.clone(),
        fields,
        traits,
    })
}

macro_rules! facet {
    ($view:ty) => {
        Facet {
            id: || TypeId::of::<$view>(),
            view: |body| {
                let event: Arc<$view> = hosted(body);
                Arc::new(event)
            },
        }
    };
}

fn facets(traits: &Traits, about_bot: bool, conversational: bool, receipt: bool) -> Vec<Facet> {
    let offered = [
        (true, facet!(HostedEvent)),
        (about_bot, facet!(dyn BotEvent)),
        (conversational, facet!(dyn Conversational)),
        (receipt, facet!(dyn WorkflowReceipt)),
        (traits.narrows.is_some(), facet!(dyn VisibilityNarrowed)),
        (traits.reaction, facet!(dyn ReplyReaction)),
        (traits.signal, facet!(dyn WorkflowSignal)),
        (traits.personal, facet!(dyn PersonalEvent)),
        (traits.requests_write, facet!(dyn WriteRequested)),
    ];
    offered.into_iter().filter(|(wanted, _)| *wanted).map(|(_, facet)| facet).collect()
}

fn check_envelope(event: &PluginEvent) -> Result<(), String> {
    if let Some(key) = &event.key {
        if key.is_empty() || key.contains('\0') {
            return Err("its key is empty or holds a NUL character".to_owned());
        }

        if key.len() > LONGEST_KEY {
            return Err(format!("its key is longer than {LONGEST_KEY} bytes"));
        }
    }

    if event.occurred_at.is_some_and(|occurred_at| !YEARS.contains(&occurred_at.year())) {
        return Err("it occurred in a year that can't be stored".to_owned());
    }

    if event.delay_seconds.is_some_and(|delay| delay > LONGEST_DELAY) {
        return Err(format!("it can be delayed by at most {LONGEST_DELAY} seconds"));
    }

    Ok(())
}

fn check_conversation(plugin: &str, conversation: &PluginConversation) -> Result<(), String> {
    let actor = &conversation.memory_actor_id;
    let hashed = actor.strip_prefix(PRIVATE).is_some_and(|hash| {
        hash.len() == HASH_LENGTH && hash.chars().all(|character| character.is_ascii_hexdigit())
    });

    if !conversation.key.starts_with(&format!("{plugin}:")) {
        return Err(format!("the key of its conversation must start with {plugin}:"));
    }

    if actor != PUBLIC_MEMORY_ACTOR && !hashed && !actor.starts_with(&format!("{PRIVATE}{plugin}")) {
        return Err(format!(
            "the memory actor must be {PUBLIC_MEMORY_ACTOR} or start with {PRIVATE}{plugin}"
        ));
    }

    Ok(())
}

fn read(traits: &'static Traits, payload: Value) -> serde_json::Result<Body> {
    let mut fields: JsonObject = serde_json::from_value(payload)?;
    let id = fields.get("id").cloned().map(serde_json::from_value).transpose()?.unwrap_or_default();

    for name in envelope_fields() {
        fields.remove(name);
    }

    let conversation = fields.remove(CONVERSATION).map(serde_json::from_value).transpose()?;
    let result = fields.remove(RESULT).map(serde_json::from_value).transpose()?;
    let bound = traits.signal || traits.requests_write;
    let binding = if bound { Some(read_field(&fields, BINDING)?) } else { None };
    let reaction = if traits.reaction { Some(serde_json::from_value(fields.clone().into())?) } else { None };

    Ok(Arc::new(HostedEvent {
        traits,
        id,
        bot_id: read_id(&fields, BOT)?,
        user_id: if traits.personal { read_field(&fields, USER)? } else { Uuid::nil() },
        message: if traits.signal { read_field(&fields, MESSAGE)? } else { String::new() },
        binding,
        reaction,
        conversation,
        result,
        fields,
    }))
}

fn read_id(fields: &JsonObject, name: &str) -> serde_json::Result<Uuid> {
    match fields.get(name) {
        None | Some(Value::Null) => Ok(Uuid::nil()),
        Some(id) => serde_json::from_value(id.clone()),
    }
}

fn read_field<T: serde::de::DeserializeOwned>(fields: &JsonObject, name: &str) -> serde_json::Result<T> {
    let field = fields.get(name).ok_or_else(|| serde_json::Error::custom(format!("{name} is missing")))?;
    serde_json::from_value(field.clone())
}

fn dump(event: &HostedEvent) -> serde_json::Result<Value> {
    let mut fields = event.fields.clone();

    if let Some(conversation) = &event.conversation {
        fields.insert(CONVERSATION.to_owned(), to_value(conversation)?);
    }

    if let Some(result) = &event.result {
        fields.insert(RESULT.to_owned(), to_value(result)?);
    }

    Ok(fields.into())
}

fn hosted(body: Body) -> Arc<HostedEvent> {
    body.downcast().unwrap_or_else(|_| unreachable!("a hosted event holds its fields"))
}

pub fn without_envelope(mut payload: JsonObject) -> JsonObject {
    for name in envelope_fields() {
        payload.remove(name);
    }

    payload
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

impl PersonalEvent for HostedEvent {
    fn user_id(&self) -> Uuid {
        self.user_id
    }
}

impl WriteRequested for HostedEvent {
    fn binding(&self) -> &BotConnectionVersion {
        self.binding.as_ref().expect("a requested write is read with its binding")
    }
}

impl WorkflowSignal for HostedEvent {
    fn message(&self) -> &str {
        &self.message
    }

    fn signalled_by(&self) -> &BotConnectionVersion {
        self.binding.as_ref().expect("a signal is read with its binding")
    }
}

impl HostedEvent {
    fn reacted(&self) -> &Reaction {
        self.reaction.as_ref().expect("a reaction is read with its fields")
    }
}

impl ReplyReaction for HostedEvent {
    fn request_id(&self) -> Uuid {
        self.reacted().request_id
    }

    fn actor_id(&self) -> &str {
        &self.reacted().actor_id
    }

    fn emoji(&self) -> &str {
        &self.reacted().emoji
    }

    fn added(&self) -> bool {
        self.reacted().added
    }
}

impl VisibilityNarrowed for HostedEvent {
    fn conversation_prefix(&self) -> String {
        self.traits.narrows.as_ref().map(|narrows| narrows.prefix.fill(&self.fields)).unwrap_or_default()
    }

    fn memory_actor_id(&self) -> String {
        let actor = self.traits.narrows.as_ref().map(|narrows| narrows.actor.fill(&self.fields));
        private_memory_actor(&[actor.as_deref().unwrap_or_default().trim_start_matches(PRIVATE)])
    }
}

impl Conversational for HostedEvent {
    fn conversation_key(&self) -> String {
        match &self.conversation {
            Some(conversation) => conversation.key.clone(),
            None => format!("{}:event:{}", self.traits.plugin, self.id),
        }
    }

    fn actor_id(&self) -> String {
        match &self.conversation {
            Some(conversation) => conversation.actor_id.clone(),
            None => self.traits.plugin.to_owned(),
        }
    }

    fn memory_actor_id(&self) -> String {
        match &self.conversation {
            Some(conversation) => conversation.memory_actor_id.clone(),
            None => private_memory_actor(&[self.traits.plugin, "event", &self.id.to_string()]),
        }
    }

    fn author_bot_id(&self) -> Option<Uuid> {
        self.conversation.as_ref().and_then(|conversation| conversation.author_bot_id)
    }

    fn starts_turn(&self) -> bool {
        self.conversation.as_ref().is_some_and(|conversation| conversation.starts_turn)
    }
}

impl WorkflowReceipt for HostedEvent {
    fn workflow_result(&self) -> Result<WorkflowResult> {
        if let Some(result) = &self.result {
            return Ok(result.clone());
        }

        let summary = || SUMMARIES.iter().find_map(|field| self.fields.get(*field)?.as_str());
        let text = self.traits.receipt_text.as_deref().or_else(summary);
        let mut data = self.fields.clone();
        data.remove(BOT);
        data.remove(CONNECTION);

        Ok(WorkflowResult { data: data.into(), ..WorkflowResult::text(text.unwrap_or_default()) })
    }
}
