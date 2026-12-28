use std::collections::BTreeMap;

use serde_json::Value;
use tanuki::prelude::*;
use tanuki::schema::JsonObject;
use tanuki::schema::channel::FileAbility;
use tanuki::schema::connection::PluginName;
use tanuki::schema::permission::Decision;

#[schema]
pub struct Manifest {
    pub name: PluginName,
    #[garde(length(min = 1, max = 1000))]
    pub description: String,
    #[garde(length(min = 1), inner(length(min = 1)))]
    pub run: Vec<String>,
    #[serde(default)]
    pub database: bool,
    #[serde(default)]
    pub environment: Vec<String>,
    #[serde(default)]
    pub connection: Option<ConnectionManifest>,
    #[serde(default)]
    #[garde(dive)]
    pub tools: Vec<ToolManifest>,
    #[serde(default)]
    #[garde(dive)]
    pub open_permissions: Vec<OpenPermission>,
    #[serde(default)]
    #[garde(dive)]
    pub events: Vec<EventManifest>,
    #[serde(default)]
    #[garde(dive)]
    pub hooks: Vec<HookManifest>,
    #[serde(default)]
    #[garde(dive)]
    pub schedules: Vec<ScheduleManifest>,
    #[serde(default)]
    pub webhook: bool,
    #[serde(default)]
    pub listens: bool,
    #[serde(default)]
    #[garde(dive)]
    pub routes: Vec<RouteManifest>,
    #[serde(default)]
    pub subscription_check: bool,
    #[serde(default)]
    pub related_events: bool,
    #[serde(default)]
    pub external_delivery: bool,
    #[serde(default)]
    pub action: Option<ActionManifest>,
    #[serde(default)]
    #[garde(dive)]
    pub chat: Option<ChatManifest>,
}

#[schema]
pub struct ConnectionManifest {
    #[serde(default = "no_fields")]
    pub credential: Value,
    #[serde(default = "no_fields")]
    pub settings: Value,
    #[serde(default = "no_fields")]
    pub bot_settings: Value,
    #[serde(default)]
    pub checkable: bool,
    #[serde(default)]
    pub credential_bound_fields: Vec<String>,
}

#[schema]
pub struct ToolManifest {
    #[serde(flatten)]
    #[garde(dive)]
    pub permission: ToolPermission,
    #[serde(default)]
    pub requires_workspace: bool,
    #[serde(default)]
    pub resolves: bool,
    #[serde(default)]
    pub result_schema: Option<Value>,
    #[serde(flatten)]
    #[garde(custom(nothing_unknown))]
    pub unknown: JsonObject,
}

#[schema]
pub struct OpenPermission {
    #[garde(length(min = 1, max = 500))]
    pub pattern: String,
    #[serde(default)]
    pub except: Option<String>,
    pub description: String,
    #[serde(default = "yes")]
    pub external_write: bool,
    #[serde(default)]
    pub read_only: bool,
    #[serde(default)]
    pub group: Option<GroupManifest>,
}

#[schema]
pub struct GroupManifest {
    pub name: String,
    #[serde(default = "unlimited")]
    pub at_most: Decision,
}

#[schema]
pub struct EventManifest {
    #[serde(rename = "type")]
    #[garde(length(min = 1, max = 200))]
    pub event_type: String,
    pub schema: Value,
    #[serde(default)]
    pub trigger_fields: Vec<String>,
    #[serde(default = "yes")]
    pub starts_workflows: bool,
    #[serde(default)]
    pub conversational: bool,
    #[serde(default = "yes")]
    pub store_unmatched: bool,
    #[serde(default)]
    pub activity: bool,
    #[serde(default)]
    pub signal: bool,
    #[serde(default)]
    pub reaction: bool,
    #[serde(default)]
    pub personal: bool,
    #[serde(default)]
    pub narrows: Option<NarrowsManifest>,
    #[serde(default)]
    pub needs: Option<String>,
}

#[schema]
pub struct NarrowsManifest {
    pub conversation_prefix: String,
    pub memory_actor_id: String,
}

#[schema]
pub struct HookManifest {
    #[garde(pattern(r"^[a-z][a-z0-9_]{0,99}$"))]
    pub name: String,
    pub event: String,
    #[serde(default)]
    pub when: BTreeMap<String, Value>,
    #[serde(default)]
    pub partition: Option<String>,
    #[serde(default)]
    pub external_write: bool,
    #[serde(default)]
    pub silent_failure: bool,
}

#[schema]
pub struct ScheduleManifest {
    #[garde(length(min = 1, max = 100))]
    pub name: String,
    pub cron: String,
}

#[schema]
pub enum RouteAccess {
    User,
    Admin,
    UsableBot,
    EditableBot,
    OwnedBot,
    Public,
}

#[schema]
pub struct RouteManifest {
    pub method: String,
    #[garde(length(min = 1, max = 300))]
    pub path: String,
    #[garde(length(min = 1))]
    pub access: Vec<RouteAccess>,
    #[serde(default)]
    pub dashboard: bool,
}

#[schema]
pub struct ActionManifest {
    pub label: String,
    #[serde(default)]
    pub title_label: Option<String>,
    pub target_hint: String,
    pub tool: String,
    #[serde(default)]
    pub receipt: Option<String>,
}

#[schema]
pub struct ChatManifest {
    pub origin: String,
    #[serde(default)]
    pub receipt: Option<String>,
    #[serde(default)]
    pub receipt_text: Option<String>,
    #[serde(default)]
    pub target_hint: String,
    #[serde(default)]
    #[garde(dive)]
    pub channels: Option<ChannelsManifest>,
}

#[schema]
pub struct ChannelsManifest {
    #[garde(dive)]
    pub permission: ToolPermission,
    #[serde(default)]
    pub max_characters: Option<usize>,
    #[serde(default)]
    #[garde(dive)]
    pub files: Option<FilesManifest>,
}

#[schema]
pub struct FilesManifest {
    #[garde(dive)]
    pub permission: ToolPermission,
    pub ability: FileAbility,
}

fn nothing_unknown(unknown: &JsonObject, (): &()) -> garde::Result {
    match unknown.keys().next() {
        Some(name) => Err(garde::Error::new(format!("{name:?} isn't a field of a tool"))),
        None => Ok(()),
    }
}

fn no_fields() -> Value {
    JsonObject::from_iter([
        ("type".to_owned(), "object".into()),
        ("properties".to_owned(), JsonObject::new().into()),
        ("additionalProperties".to_owned(), false.into()),
    ])
    .into()
}

fn yes() -> bool {
    true
}

fn unlimited() -> Decision {
    Decision::Allow
}
