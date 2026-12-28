use serde::Serialize;
use serde_json::Value;
use tanuki_plugin::protocol::{ConnectionVersion, PluginContext, PluginEvent};
use tanuki_plugin::{Refusal, Result};
use uuid::Uuid;

use crate::connection::Assignment;
use crate::schema::IssueReference;

pub const REGRESSED: &str = "sentry.issue.regressed";

const STATUS_CHANGED: &str = "sentry.issue_status.changed";
const ASSIGNED: &str = "sentry.issue.assigned";
const NOTE_ADDED: &str = "sentry.note.added";

pub enum Change {
    Status(String),
    Assignee(Option<String>),
    Note(String),
}

#[derive(Serialize)]
pub struct IssueRegressed {
    pub bot_id: Uuid,
    pub binding: ConnectionVersion,
    pub message: String,
    pub organization: String,
    pub project: String,
    pub environment: Option<String>,
    pub issue_id: String,
    pub transition_id: String,
}

#[derive(Serialize)]
struct IssueChanged<'a> {
    bot_id: Uuid,
    connection_id: Uuid,
    organization: &'a str,
    issue: &'a IssueReference,
    #[serde(flatten)]
    change: Details,
}

#[derive(Serialize)]
#[serde(untagged)]
enum Details {
    Status { status: String, changed_by: Option<Uuid> },
    Assignee { assignee: Option<String>, assigned_by: Option<Uuid> },
    Note { note_id: String, added_by: Option<Uuid> },
}

impl Change {
    pub fn event(
        self,
        context: &PluginContext,
        assignment: &Assignment,
        issue: &IssueReference,
    ) -> Result<PluginEvent> {
        let (connection_id, person) = (assignment.connection_id, context.speaker_user_id);
        let (event_type, key, change) = match self {
            Self::Status(status) => (STATUS_CHANGED, None, Details::Status { status, changed_by: person }),
            Self::Assignee(assignee) => (ASSIGNED, None, Details::Assignee { assignee, assigned_by: person }),
            Self::Note(note_id) => {
                let key = format!("{NOTE_ADDED}:{connection_id}:{note_id}");
                (NOTE_ADDED, Some(key), Details::Note { note_id, added_by: person })
            }
        };
        let organization = &assignment.settings.organization;

        event(
            event_type,
            key,
            &IssueChanged { bot_id: context.bot.id, connection_id, organization, issue, change },
        )
    }
}

pub fn event(event_type: &str, key: Option<String>, data: &impl Serialize) -> Result<PluginEvent> {
    let data = match serde_json::to_value(data) {
        Ok(Value::Object(data)) => data,
        _ => return Err(Refusal::permanent(format!("{event_type} couldn't be written"))),
    };

    Ok(PluginEvent { event_type: event_type.to_owned(), key, data, ..PluginEvent::default() })
}
