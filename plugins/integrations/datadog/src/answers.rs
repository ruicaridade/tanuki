use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{Map, Value};

pub type JsonObject = Map<String, Value>;

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Refusal {
    pub errors: Vec<Value>,
}

#[derive(Deserialize)]
pub struct Found<T> {
    #[serde(default)]
    pub data: T,
    #[serde(default)]
    pub meta: Meta,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Meta {
    pub status: Option<String>,
    pub page: NextPage,
    pub warnings: Vec<Warning>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct NextPage {
    pub after: Option<String>,
}

#[derive(Deserialize)]
pub struct Warning {
    pub title: Option<String>,
    pub detail: Option<String>,
}

#[derive(Deserialize)]
pub struct Log {
    #[serde(default)]
    pub attributes: LogAttributes,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct LogAttributes {
    pub timestamp: Option<DateTime<Utc>>,
    pub status: Option<String>,
    pub service: Option<String>,
    pub host: Option<String>,
    pub message: Option<String>,
    pub tags: Vec<String>,
    pub attributes: JsonObject,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Buckets {
    pub buckets: Vec<Bucket>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Bucket {
    pub by: JsonObject,
    pub computes: JsonObject,
}

#[derive(Deserialize)]
pub struct Span {
    #[serde(default)]
    pub attributes: SpanAttributes,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct SpanAttributes {
    pub trace_id: Option<String>,
    pub span_id: Option<String>,
    pub parent_id: Option<String>,
    pub service: Option<String>,
    pub resource_name: Option<String>,
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub env: Option<String>,
    pub start_timestamp: Option<DateTime<Utc>>,
    pub end_timestamp: Option<DateTime<Utc>>,
    pub attributes: JsonObject,
    pub custom: JsonObject,
}

#[derive(Deserialize)]
pub struct Item<T> {
    pub data: T,
}

#[derive(Deserialize)]
pub struct Trace {
    pub attributes: TraceAttributes,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct TraceAttributes {
    pub is_truncated: bool,
    pub spans: Vec<TraceSpan>,
}

#[derive(Deserialize)]
pub struct TraceSpan {
    #[serde(rename = "spanID")]
    pub id: u64,
    #[serde(rename = "parentID")]
    pub parent_id: u64,
    #[serde(default)]
    pub service: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub resource: String,
    #[serde(default, rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub error: i64,
    #[serde(rename = "startTime")]
    pub start: i64,
    pub duration: i64,
    #[serde(default)]
    pub meta: JsonObject,
    #[serde(default)]
    pub metrics: JsonObject,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Metrics {
    pub status: Option<String>,
    pub error: Option<String>,
    pub series: Vec<Series>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Series {
    pub metric: Option<String>,
    pub scope: Option<String>,
    pub pointlist: Vec<Point>,
    pub unit: Option<Vec<Option<Unit>>>,
}

#[derive(Clone, Copy, Deserialize)]
pub struct Point(pub f64, pub Option<f64>);

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Unit {
    pub short_name: Option<String>,
    pub name: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Monitors {
    pub monitors: Vec<MonitorSummary>,
    pub metadata: MonitorsMeta,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct MonitorsMeta {
    pub total_count: Option<usize>,
}

#[derive(Deserialize)]
pub struct MonitorSummary {
    pub id: u64,
    #[serde(default)]
    pub name: String,
    pub status: Option<String>,
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub query: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    pub last_triggered_ts: Option<i64>,
}

#[derive(Deserialize)]
pub struct Monitor {
    pub id: u64,
    #[serde(default)]
    pub name: String,
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub overall_state: Option<String>,
    #[serde(default)]
    pub query: String,
    #[serde(default)]
    pub message: String,
    pub priority: Option<i64>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub state: MonitorState,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct MonitorState {
    pub groups: BTreeMap<String, MonitorGroup>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct MonitorGroup {
    pub name: Option<String>,
    pub status: Option<String>,
    pub last_triggered_ts: Option<i64>,
    pub last_resolved_ts: Option<i64>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Issues {
    #[serde(rename = "data")]
    pub counts: Vec<IssueCount>,
    #[serde(rename = "included")]
    pub issues: Vec<Issue>,
}

#[derive(Deserialize)]
pub struct IssueCount {
    pub id: String,
    #[serde(default)]
    pub attributes: Counts,
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(default)]
pub struct Counts {
    pub total_count: Option<u64>,
    pub impacted_users: Option<u64>,
}

#[derive(Deserialize)]
pub struct Issue {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub attributes: IssueAttributes,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct IssueAttributes {
    pub error_message: Option<String>,
    pub error_type: Option<String>,
    pub file_path: Option<String>,
    pub function_name: Option<String>,
    pub first_seen: Option<i64>,
    pub last_seen: Option<i64>,
    pub first_seen_version: Option<String>,
    pub last_seen_version: Option<String>,
    pub service: Option<String>,
    pub state: Option<String>,
}
