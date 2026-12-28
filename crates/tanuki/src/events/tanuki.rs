use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::event::event;
use crate::events::WriteRequested;
use crate::schema::JsonObject;
use crate::schema::connection::BotConnectionVersion;
use crate::schema::settings::SettingsSection;

#[event("tanuki.started", trigger_fields(version))]
pub struct TanukiStarted {
    pub version: String,
}

#[event("tanuki.models.changed", starts_workflows = false)]
pub struct ModelsChanged {
    pub runtime: String,
}

#[event("tanuki.settings.changed", starts_workflows = false)]
pub struct SettingsChanged {
    pub section: SettingsSection,
    pub changed_by: Uuid,
}

#[event("tanuki.delivery.requested", is(WriteRequested), starts_workflows = false)]
pub struct DeliveryRequested {
    pub binding: BotConnectionVersion,
    pub plugin: String,
    pub tool: String,
    pub arguments: JsonObject,
}

#[event("schedule.fired", starts_workflows = false, upgrade = rename_slot)]
pub struct ScheduleFired {
    pub name: String,
    pub at: DateTime<Utc>,
}

fn rename_slot(mut payload: JsonObject) -> JsonObject {
    if payload.remove("slot").is_some() && !payload.contains_key("at") {
        let moment = payload.get("occurred_at").cloned().unwrap_or_default();
        payload.insert("at".to_owned(), moment);
    }

    payload
}

#[event("tanuki.hook.failed", trigger_fields(hook, attempts))]
pub struct HookFailed {
    pub event_id: Uuid,
    pub hook: String,
    pub attempts: u32,
    pub error: String,
    #[serde(default)]
    pub operation: Option<String>,
    #[serde(default)]
    pub operation_id: Option<Uuid>,
}

#[event("tanuki.hook.recovered", starts_workflows = false)]
pub struct HookRecovered {
    pub event_id: Uuid,
    pub hook: String,
    pub attempts: u32,
    pub error: String,
}

#[event("tanuki.hook_retry.requested")]
pub struct HookRetryRequested {
    pub failure_id: Uuid,
    pub requested_by: Uuid,
}

#[event("tanuki.hook_failure.resolved")]
pub struct HookFailureResolved {
    pub failure_id: Uuid,
    pub resolved_by: Uuid,
}
