use tanuki::prelude::*;
use tanuki::schema::connection::BotConnectionVersion;

use crate::schema::IssueReference;

#[event(
    "sentry.issue_status.changed",
    is(BotEvent),
    trigger_fields(organization, issue.project, issue.short_id, issue.url, status)
)]
pub struct IssueStatusChanged {
    pub bot_id: Uuid,
    pub connection_id: Uuid,
    pub organization: String,
    pub issue: IssueReference,
    pub status: String,
    pub changed_by: Option<Uuid>,
}

#[event(
    "sentry.issue.assigned",
    is(BotEvent),
    trigger_fields(organization, issue.project, issue.short_id, issue.url)
)]
pub struct IssueAssigned {
    pub bot_id: Uuid,
    pub connection_id: Uuid,
    pub organization: String,
    pub issue: IssueReference,
    pub assignee: Option<String>,
    pub assigned_by: Option<Uuid>,
}

#[event(
    "sentry.note.added",
    is(BotEvent),
    trigger_fields(organization, issue.project, issue.short_id, issue.url)
)]
pub struct NoteAdded {
    pub bot_id: Uuid,
    pub connection_id: Uuid,
    pub organization: String,
    pub issue: IssueReference,
    pub note_id: String,
    pub added_by: Option<Uuid>,
}

#[event(
    "sentry.issue.regressed",
    is(BotEvent, WorkflowSignal),
    trigger_fields(organization, project, environment, issue_id)
)]
pub struct IssueRegressed {
    pub bot_id: Uuid,
    pub binding: BotConnectionVersion,
    pub message: String,
    pub organization: String,
    pub project: String,
    pub environment: Option<String>,
    pub issue_id: String,
    pub transition_id: String,
}

impl WorkflowSignal for IssueRegressed {
    fn message(&self) -> &str {
        &self.message
    }

    fn signalled_by(&self) -> &BotConnectionVersion {
        &self.binding
    }
}
