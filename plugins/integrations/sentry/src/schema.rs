use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use garde::Validate;
use schemars::JsonSchema;
use secrecy::{ExposeSecret, SecretString};
use serde::Deserialize;
use tanuki::prelude::*;
use tanuki::schema::text::text;
use tanuki::secrets::Password;
use url::Url;

const ISSUE: &str = "The issue's numeric id or short id, as 12345 or BACKEND-1A3";
const PERIOD: &str = "How far back to look, as 1h, 24h, 14d or 90d";

text!(pub Slug(1..=100) matching r"^[a-z0-9][a-z0-9_-]*$");
text!(pub IssueId(1..=100) matching r"^[A-Za-z0-9][A-Za-z0-9_-]*$");
text!(pub EventId(32..=32) matching r"^[0-9a-fA-F]+$");
text!(pub Period(2..=5) matching r"^[1-9][0-9]*[mhdw]$");
text!(pub SearchQuery(0..=1000));
text!(pub Environment(0..=100));
text!(pub Assignee(1..=200));
text!(pub NoteText(1..=5000));
text!(pub RuleLabel(1..=200));

#[derive(Deserialize, JsonSchema, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
pub struct SentryCredential {
    #[garde(custom(header_safe))]
    #[schemars(
        with = "Password",
        description = "An internal integration's token with Project, Issue & Event and Organization \
            read access; add Issue & Event write access for connections that aren't read-only"
    )]
    pub token: SecretString,
}

#[schema]
pub struct SentryConnectionSettings {
    #[schemars(description = "The organization's slug")]
    pub organization: Slug,
    #[serde(default = "sentry_io")]
    #[garde(custom(web_address))]
    #[schemars(
        with = "String",
        extend("format" = "uri"),
        description = "Sentry's address: https://sentry.io, a regional URL such as https://de.sentry.io, \
            or a self-hosted server"
    )]
    #[schema(value_type = String)]
    pub base_url: Url,
    #[serde(default = "yes")]
    #[schemars(description = "Offer only read tools, even when the token could change issues")]
    pub read_only: bool,
}

#[schema]
pub struct SentryBotSettings {
    #[serde(default)]
    #[schemars(description = "Project slugs the bot may see; empty means every project")]
    pub projects: Vec<Slug>,
}

impl SentryBotSettings {
    pub fn allows(&self, project: &str) -> bool {
        self.projects.is_empty() || self.projects.iter().any(|allowed| **allowed == *project)
    }
}

#[derive(Clone, Deserialize, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
pub struct SentryWebhook {
    #[garde(custom(header_safe))]
    pub client_secret: SecretString,
    pub installation_id: Uuid,
    pub organization: Slug,
    #[serde(default = "sentry_io")]
    #[garde(custom(web_address))]
    pub base_url: Url,
    pub regression_rule: Option<RuleLabel>,
}

impl SentryWebhook {
    pub fn serves(&self, settings: &SentryConnectionSettings) -> bool {
        let address = |url: &Url| url.as_str().trim_end_matches('/').to_owned();
        self.organization == settings.organization && address(&self.base_url) == address(&settings.base_url)
    }
}

#[schema]
#[derive(Default)]
pub enum IssueSort {
    #[default]
    Date,
    New,
    Freq,
    User,
}

#[schema]
#[derive(Default)]
pub enum EventChoice {
    #[default]
    Recommended,
    Latest,
}

#[schema]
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

#[schema]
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

#[schema]
pub struct IssueRead {
    #[schemars(description = ISSUE)]
    pub issue: IssueId,
    #[serde(default)]
    #[schemars(description = "Which event to show: Sentry's recommended one, or the latest")]
    pub event: EventChoice,
}

#[schema]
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

#[schema]
pub struct EventRead {
    #[schemars(description = "The event's project slug")]
    pub project: Slug,
    #[schemars(description = "The event's 32-character hexadecimal id")]
    pub event_id: EventId,
}

#[schema]
pub struct IssueStatusUpdate {
    #[schemars(description = ISSUE)]
    pub issue: IssueId,
    pub status: IssueStatus,
}

#[schema]
#[schemars(extend("required" = ["issue", "assignee"]))]
pub struct IssueAssign {
    #[schemars(description = ISSUE)]
    pub issue: IssueId,
    #[serde(deserialize_with = "Option::deserialize")]
    #[schemars(description = "A member's email or username, user:<id> or team:<id>; null to unassign")]
    pub assignee: Option<Assignee>,
}

#[schema]
pub struct NoteCreate {
    #[schemars(description = ISSUE)]
    pub issue: IssueId,
    pub text: NoteText,
}

#[schema]
pub struct IssueReference {
    pub id: String,
    pub short_id: String,
    pub project: String,
    pub url: String,
}

#[schema]
pub struct ProjectListItem {
    pub slug: String,
    pub name: String,
    pub platform: Option<String>,
}

#[schema]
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

#[schema]
pub struct Frame {
    pub location: String,
    pub function: Option<String>,
    pub line: Option<i64>,
    pub in_app: bool,
    pub context: Vec<String>,
}

#[schema]
#[derive(Default)]
pub struct Trace {
    pub frames: Vec<Frame>,
    pub omitted_frames: usize,
}

#[schema]
pub struct Exception {
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub value: Option<String>,
    pub handled: Option<bool>,
    pub frames: Vec<Frame>,
    pub omitted_frames: usize,
}

#[schema]
pub struct Thread {
    pub name: Option<String>,
    pub frames: Vec<Frame>,
    pub omitted_frames: usize,
}

#[schema]
pub struct Breadcrumb {
    pub timestamp: Option<DateTime<Utc>>,
    pub category: Option<String>,
    pub level: Option<String>,
    pub message: Option<String>,
    pub data: Option<String>,
}

#[schema]
pub struct WebRequest {
    pub method: Option<String>,
    pub url: Option<String>,
}

#[schema]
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

#[schema]
pub struct IssueDetail {
    pub issue: IssueListItem,
    pub event: Option<EventDetail>,
}

#[schema]
pub struct EventListItem {
    pub event_id: String,
    pub occurred_at: Option<DateTime<Utc>>,
    pub message: Option<String>,
    pub release: Option<String>,
    pub environment: Option<String>,
}

#[schema]
pub struct NoteDetail {
    pub id: String,
    pub issue: IssueListItem,
}

fn yes() -> bool {
    true
}

fn ten() -> usize {
    10
}

fn sentry_io() -> Url {
    Url::parse("https://sentry.io").expect("a valid address")
}

fn unresolved() -> SearchQuery {
    "is:unresolved".parse().expect("a valid query")
}

fn two_weeks() -> Period {
    "14d".parse().expect("a valid period")
}

fn header_safe(secret: &SecretString, (): &()) -> garde::Result {
    let secret = secret.expose_secret();

    if secret.is_empty() || !secret.bytes().all(|byte| byte.is_ascii_graphic()) {
        return Err(garde::Error::new("must be printable ASCII with no spaces"));
    }

    Ok(())
}

fn web_address(url: &Url, (): &()) -> garde::Result {
    if url.scheme() == "https" { Ok(()) } else { Err(garde::Error::new("must be an https address")) }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use tanuki::schema::parse;

    use super::{SentryConnectionSettings, SentryWebhook};

    fn webhook(base_url: &str) -> SentryWebhook {
        let webhook = json!({
            "client_secret": "secret", "installation_id": uuid(), "organization": "acme", "base_url": base_url,
        });
        parse(webhook).unwrap()
    }

    fn uuid() -> &'static str {
        "019b0000-0000-7000-8000-000000000001"
    }

    #[test]
    fn a_webhook_serves_only_its_own_server_and_organization() {
        let serves = |base_url: &str, organization: &str| {
            let settings = json!({ "organization": organization, "base_url": base_url });
            webhook("https://de.sentry.io").serves(&parse(settings).unwrap())
        };

        assert!(serves("https://de.sentry.io/", "acme"));
        assert!(!serves("https://sentry.example.org", "acme"));
        assert!(!serves("https://sentry.io", "acme"));
        assert!(!serves("https://de.sentry.io", "other"));
    }

    #[test]
    fn a_server_address_uses_https() {
        let settings = json!({ "organization": "acme", "base_url": "http://sentry.example.org" });
        assert!(parse::<SentryConnectionSettings>(settings).is_err());
    }
}
