use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use garde::Validate;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use strum::Display;

use crate::text::text;

const ISSUE: &str = "The issue's numeric id or short id, as 12345 or BACKEND-1A3";
const PERIOD: &str = "How far back to look, as 1h, 24h, 14d or 90d";

text!(Slug(1..=100) matching r"^[a-z0-9][a-z0-9_-]*$");
text!(IssueId(1..=100) matching r"^[A-Za-z0-9][A-Za-z0-9_-]*$");
text!(EventId(32..=32) matching r"^[0-9a-fA-F]+$");
text!(Period(2..=5) matching r"^[1-9][0-9]*[mhdw]$");
text!(SearchQuery(0..=1000));
text!(Environment(0..=100));
text!(Assignee(1..=200));
text!(NoteText(1..=5000));
text!(RuleLabel(1..=200));

#[derive(Deserialize, JsonSchema, Validate)]
#[serde(deny_unknown_fields)]
pub struct NoInput {}

#[derive(Clone, Copy, Default, Deserialize, Display, JsonSchema, Serialize)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum IssueSort {
    #[default]
    Date,
    New,
    Freq,
    User,
}

#[derive(Clone, Copy, Default, Deserialize, Display, JsonSchema, Serialize)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum EventChoice {
    #[default]
    Recommended,
    Latest,
}

#[derive(Clone, Copy, Deserialize, Display, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum IssueStatus {
    Resolved,
    Unresolved,
    Ignored,
}

impl IssueStatus {
    pub fn substatus(self) -> Option<&'static str> {
        match self {
            Self::Resolved => None,
            Self::Unresolved => Some("ongoing"),
            Self::Ignored => Some("archived_until_escalating"),
        }
    }
}

#[derive(Deserialize, JsonSchema, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
pub struct IssueSearch {
    #[serde(default = "unresolved")]
    #[schemars(description = "Sentry search syntax, as is:unresolved level:error TypeError")]
    pub query: SearchQuery,
    #[schemars(description = "Limit to one project slug")]
    pub project: Option<Slug>,
    #[schemars(description = "Limit to one environment")]
    pub environment: Option<Environment>,
    #[serde(default = "two_weeks")]
    #[schemars(description = PERIOD)]
    pub period: Period,
    #[serde(default)]
    pub sort: IssueSort,
    #[serde(default = "ten")]
    #[garde(range(min = 1, max = 25))]
    pub limit: usize,
}

#[derive(Deserialize, JsonSchema, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
pub struct IssueRead {
    #[schemars(description = ISSUE)]
    pub issue: IssueId,
    #[serde(default)]
    #[schemars(description = "Which event to show: Sentry's recommended one, or the latest")]
    pub event: EventChoice,
}

#[derive(Deserialize, JsonSchema, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
pub struct IssueEvents {
    #[schemars(description = ISSUE)]
    pub issue: IssueId,
    #[serde(default = "two_weeks")]
    #[schemars(description = PERIOD)]
    pub period: Period,
    #[serde(default = "ten")]
    #[garde(range(min = 1, max = 50))]
    pub limit: usize,
}

#[derive(Deserialize, JsonSchema, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
pub struct EventRead {
    #[schemars(description = "The event's project slug")]
    pub project: Slug,
    #[schemars(description = "The event's 32-character hexadecimal id")]
    pub event_id: EventId,
}

#[derive(Deserialize, JsonSchema, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
pub struct IssueStatusUpdate {
    #[schemars(description = ISSUE)]
    pub issue: IssueId,
    pub status: IssueStatus,
}

#[derive(Deserialize, JsonSchema, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
#[schemars(extend("required" = ["issue", "assignee"]))]
pub struct IssueAssign {
    #[schemars(description = ISSUE)]
    pub issue: IssueId,
    #[serde(deserialize_with = "Option::deserialize")]
    #[schemars(description = "A member's email or username, user:<id> or team:<id>; null to unassign")]
    pub assignee: Option<Assignee>,
}

#[derive(Deserialize, JsonSchema, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
pub struct NoteCreate {
    #[schemars(description = ISSUE)]
    pub issue: IssueId,
    pub text: NoteText,
}

#[derive(Serialize)]
pub struct IssueReference {
    pub id: String,
    pub short_id: String,
    pub project: String,
    pub url: String,
}

#[derive(Serialize)]
pub struct ProjectListItem {
    pub slug: String,
    pub name: String,
    pub platform: Option<String>,
}

#[derive(Serialize)]
pub struct IssueListItem {
    pub id: String,
    pub short_id: String,
    pub title: String,
    pub culprit: Option<String>,
    pub status: String,
    pub substatus: Option<String>,
    pub level: Option<String>,
    pub project: String,
    pub events: u64,
    pub users: u64,
    pub first_seen: Option<DateTime<Utc>>,
    pub last_seen: Option<DateTime<Utc>>,
    pub assigned_to: Option<String>,
    pub url: String,
}

impl IssueListItem {
    pub fn reference(&self) -> IssueReference {
        IssueReference {
            id: self.id.clone(),
            short_id: self.short_id.clone(),
            project: self.project.clone(),
            url: self.url.clone(),
        }
    }
}

#[derive(Serialize)]
pub struct Frame {
    pub location: String,
    pub function: Option<String>,
    pub line: Option<i64>,
    pub in_app: bool,
    pub context: Vec<String>,
}

#[derive(Default, Serialize)]
pub struct Trace {
    pub frames: Vec<Frame>,
    pub omitted_frames: usize,
}

#[derive(Serialize)]
pub struct Exception {
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub value: Option<String>,
    pub handled: Option<bool>,
    pub frames: Vec<Frame>,
    pub omitted_frames: usize,
}

#[derive(Serialize)]
pub struct Thread {
    pub name: Option<String>,
    pub frames: Vec<Frame>,
    pub omitted_frames: usize,
}

#[derive(Serialize)]
pub struct Breadcrumb {
    pub timestamp: Option<DateTime<Utc>>,
    pub category: Option<String>,
    pub level: Option<String>,
    pub message: Option<String>,
    pub data: Option<String>,
}

#[derive(Serialize)]
pub struct WebRequest {
    pub method: Option<String>,
    pub url: Option<String>,
}

#[derive(Serialize)]
pub struct EventDetail {
    pub event_id: String,
    pub issue_id: Option<String>,
    pub project: String,
    pub title: String,
    pub message: Option<String>,
    pub platform: Option<String>,
    pub occurred_at: Option<DateTime<Utc>>,
    pub release: Option<String>,
    pub environment: Option<String>,
    pub tags: BTreeMap<String, String>,
    pub exceptions: Vec<Exception>,
    pub thread: Option<Thread>,
    pub request: Option<WebRequest>,
    pub breadcrumbs: Vec<Breadcrumb>,
    pub omitted_breadcrumbs: usize,
}

#[derive(Serialize)]
pub struct IssueDetail {
    pub issue: IssueListItem,
    pub event: Option<EventDetail>,
}

#[derive(Serialize)]
pub struct EventListItem {
    pub event_id: String,
    pub occurred_at: Option<DateTime<Utc>>,
    pub message: Option<String>,
    pub release: Option<String>,
    pub environment: Option<String>,
}

#[derive(Serialize)]
pub struct NoteDetail {
    pub id: String,
    pub issue: IssueListItem,
}

fn ten() -> usize {
    10
}

fn unresolved() -> SearchQuery {
    "is:unresolved".parse().expect("a valid query")
}

fn two_weeks() -> Period {
    "14d".parse().expect("a valid period")
}
