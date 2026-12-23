use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use serde_with::{DisplayFromStr, PickFirst, serde_as, skip_serializing_none};

#[derive(Clone, Deserialize)]
pub struct Project {
    pub id: String,
    pub slug: String,
    pub name: String,
    pub platform: Option<String>,
}

#[derive(Clone, Deserialize)]
pub struct ProjectReference {
    pub slug: String,
}

#[derive(Clone, Default, Deserialize)]
pub struct Actor {
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub id: Option<String>,
    pub name: Option<String>,
    pub email: Option<String>,
}

#[serde_as]
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Issue {
    pub id: String,
    pub short_id: Option<String>,
    pub title: String,
    pub culprit: Option<String>,
    pub permalink: String,
    pub status: String,
    pub substatus: Option<String>,
    pub level: Option<String>,
    #[serde(default)]
    #[serde_as(as = "PickFirst<(_, DisplayFromStr)>")]
    pub count: u64,
    #[serde(default)]
    #[serde_as(as = "PickFirst<(_, DisplayFromStr)>")]
    pub user_count: u64,
    pub first_seen: Option<DateTime<Utc>>,
    pub last_seen: Option<DateTime<Utc>>,
    pub project: ProjectReference,
    pub assigned_to: Option<Actor>,
}

#[derive(Deserialize)]
pub struct Tag {
    pub key: String,
    pub value: Option<String>,
}

#[derive(Deserialize)]
pub struct Release {
    pub version: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    #[serde(rename = "eventID")]
    pub event_id: String,
    #[serde(rename = "groupID")]
    pub group_id: Option<String>,
    #[serde(default)]
    pub title: String,
    pub message: Option<String>,
    pub platform: Option<String>,
    pub date_created: Option<DateTime<Utc>>,
    #[serde(default)]
    pub tags: Vec<Tag>,
    pub release: Option<Release>,
    #[serde(default)]
    pub entries: Vec<Entry>,
}

#[derive(Deserialize)]
pub struct Entry {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub data: Value,
}

#[derive(Deserialize)]
#[serde(bound = "T: Deserialize<'de>")]
pub struct Values<T> {
    #[serde(default)]
    pub values: Vec<T>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Frame {
    pub filename: Option<String>,
    pub abs_path: Option<String>,
    pub module: Option<String>,
    pub function: Option<String>,
    pub line_no: Option<i64>,
    pub in_app: Option<bool>,
    #[serde(default)]
    pub context: Vec<(i64, Option<String>)>,
}

#[derive(Deserialize)]
pub struct Stacktrace {
    #[serde(default)]
    pub frames: Vec<Frame>,
}

#[derive(Deserialize)]
pub struct Mechanism {
    pub handled: Option<bool>,
}

#[derive(Deserialize)]
pub struct Exception {
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub value: Option<String>,
    pub mechanism: Option<Mechanism>,
    pub stacktrace: Option<Stacktrace>,
}

#[derive(Deserialize)]
pub struct Thread {
    pub name: Option<String>,
    pub crashed: Option<bool>,
    pub current: Option<bool>,
    pub stacktrace: Option<Stacktrace>,
}

#[derive(Deserialize)]
pub struct Breadcrumb {
    pub timestamp: Option<DateTime<Utc>>,
    pub category: Option<String>,
    pub level: Option<String>,
    pub message: Option<String>,
    pub data: Option<Value>,
}

#[derive(Deserialize)]
pub struct WebRequest {
    pub method: Option<String>,
    pub url: Option<String>,
}

#[derive(Deserialize)]
pub struct Message {
    pub formatted: Option<String>,
    pub message: Option<String>,
}

#[skip_serializing_none]
#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IssueUpdate {
    pub status: Option<String>,
    pub substatus: Option<String>,
    pub assigned_to: Option<String>,
}

#[derive(Deserialize)]
pub struct Note {
    pub id: String,
}

#[derive(Deserialize)]
pub struct Refusal {
    pub detail: Option<Value>,
}
