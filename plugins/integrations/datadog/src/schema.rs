use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use tanuki::prelude::*;
use tanuki::schema::text::text;

use crate::moment::{Moment, Unit};

text!(pub Facet(1..=200));
text!(pub TraceId(1..=39) matching r"^(?:[0-9a-fA-F]{1,32}|[0-9]{1,39})$");
text!(pub IssueId(1..=64) matching r"^[A-Za-z0-9-]+$");

#[schema]
pub struct LogSearch {
    #[serde(default = "everything")]
    #[schemars(description = "Log search query, such as 'status:error @http.status_code:500 timeout'")]
    #[garde(length(chars, max = 2000))]
    pub query: String,
    #[serde(default = "an_hour_ago")]
    pub start: Moment,
    #[serde(default = "now")]
    pub end: Moment,
    #[serde(default = "twenty")]
    #[garde(range(min = 1, max = 50))]
    pub limit: usize,
}

#[schema]
pub struct LogCount {
    #[serde(default = "everything")]
    #[schemars(description = "Log search query to count over")]
    #[garde(length(chars, max = 2000))]
    pub query: String,
    #[serde(default = "an_hour_ago")]
    pub start: Moment,
    #[serde(default = "now")]
    pub end: Moment,
    #[schemars(description = "Facet to group counts by, such as 'status', 'service' or '@error.kind'")]
    pub facet: Facet,
    #[serde(default = "ten")]
    #[garde(range(min = 1, max = 50))]
    #[schemars(description = "How many top values to return")]
    pub limit: usize,
}

#[schema]
pub struct SpanSearch {
    #[serde(default = "everything")]
    #[schemars(description = "Span search query, such as 'status:error resource_name:\"GET /orders\"'")]
    #[garde(length(chars, max = 2000))]
    pub query: String,
    #[serde(default = "an_hour_ago")]
    pub start: Moment,
    #[serde(default = "now")]
    pub end: Moment,
    #[serde(default = "twenty")]
    #[garde(range(min = 1, max = 50))]
    pub limit: usize,
}

#[schema]
pub struct TraceRead {
    #[schemars(description = "Trace ID as hex or decimal, as a span's trace_id shows it")]
    pub trace_id: TraceId,
}

#[schema]
pub struct MetricQuery {
    #[schemars(description = "Metric query, such as \
        'sum:trace.http.request.errors{service:web,env:prod} by {resource_name}.as_count()'")]
    #[garde(length(chars, max = 2000))]
    pub query: String,
    #[serde(default = "an_hour_ago")]
    pub start: Moment,
    #[serde(default = "now")]
    pub end: Moment,
    #[serde(default = "twenty")]
    #[garde(range(min = 2, max = 60))]
    #[schemars(description = "Points to keep per series after downsampling")]
    pub points: usize,
}

#[schema]
pub struct MonitorSearch {
    #[serde(default)]
    #[schemars(description = "Monitor search query, such as 'status:alert' or 'service:web env:prod'")]
    #[garde(length(chars, max = 2000))]
    pub query: String,
    #[serde(default = "twenty")]
    #[garde(range(min = 1, max = 50))]
    pub limit: usize,
}

#[schema]
pub struct MonitorRead {
    #[garde(range(min = 1))]
    pub monitor_id: u64,
}

#[schema]
pub struct IssueSearch {
    #[serde(default = "everything")]
    #[schemars(description = "Error search query, such as 'service:web @error.type:TimeoutError'")]
    #[garde(length(chars, max = 2000))]
    pub query: String,
    #[serde(default = "a_day_ago")]
    pub start: Moment,
    #[serde(default = "now")]
    pub end: Moment,
    #[serde(default = "twenty")]
    #[garde(range(min = 1, max = 50))]
    pub limit: usize,
}

#[schema]
pub struct IssueRead {
    pub issue_id: IssueId,
}

#[schema]
pub struct LogMatches {
    pub query: String,
    pub logs: Vec<LogDetail>,
    pub truncated: bool,
    pub warnings: Vec<String>,
}

#[schema]
pub struct LogDetail {
    pub timestamp: Option<DateTime<Utc>>,
    pub status: Option<String>,
    pub service: Option<String>,
    pub host: Option<String>,
    pub message: String,
    pub attributes: BTreeMap<String, String>,
    pub tags: Vec<String>,
}

#[schema]
pub struct LogCounts {
    pub query: String,
    pub facet: String,
    pub buckets: Vec<LogBucket>,
    pub warnings: Vec<String>,
}

#[schema]
pub struct LogBucket {
    pub value: String,
    pub count: f64,
}

#[schema]
pub struct SpanMatches {
    pub query: String,
    pub spans: Vec<SpanDetail>,
    pub truncated: bool,
    pub warnings: Vec<String>,
}

#[schema]
pub struct SpanDetail {
    pub trace_id: Option<String>,
    pub span_id: Option<String>,
    pub parent_id: Option<String>,
    pub service: Option<String>,
    pub resource: Option<String>,
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub env: Option<String>,
    pub start: Option<DateTime<Utc>>,
    pub duration_ms: Option<f64>,
    pub attributes: BTreeMap<String, String>,
}

#[schema]
pub struct TraceDetail {
    pub trace_id: String,
    pub span_count: usize,
    pub error_count: usize,
    pub services: Vec<String>,
    pub duration_ms: f64,
    pub spans: Vec<TraceSpanDetail>,
    pub truncated: bool,
}

#[schema]
pub struct TraceSpanDetail {
    pub span_id: String,
    pub parent_id: String,
    pub service: String,
    pub name: String,
    pub resource: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub error: bool,
    pub start_offset_ms: f64,
    pub duration_ms: f64,
    pub tags: BTreeMap<String, String>,
}

#[schema]
pub struct MetricResult {
    pub query: String,
    pub series: Vec<SeriesDetail>,
    pub truncated: bool,
    pub error: Option<String>,
}

#[schema]
pub struct SeriesDetail {
    pub metric: Option<String>,
    pub scope: Option<String>,
    pub unit: Option<String>,
    pub interval_seconds: Option<f64>,
    pub minimum: Option<f64>,
    pub maximum: Option<f64>,
    pub average: Option<f64>,
    pub last: Option<f64>,
    pub points: Vec<(DateTime<Utc>, Option<f64>)>,
}

#[schema]
pub struct MonitorMatches {
    pub query: String,
    pub total: Option<usize>,
    pub monitors: Vec<MonitorListItem>,
    pub truncated: bool,
}

#[schema]
pub struct MonitorListItem {
    pub id: u64,
    pub name: String,
    pub status: Option<String>,
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub query: Option<String>,
    pub tags: Vec<String>,
    pub last_triggered: Option<DateTime<Utc>>,
}

#[schema]
pub struct MonitorDetail {
    pub id: u64,
    pub name: String,
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub status: Option<String>,
    pub query: String,
    pub message: String,
    pub priority: Option<i64>,
    pub tags: Vec<String>,
    pub groups: Vec<MonitorGroupDetail>,
    pub groups_truncated: bool,
}

#[schema]
pub struct MonitorGroupDetail {
    pub name: String,
    pub status: Option<String>,
    pub last_triggered: Option<DateTime<Utc>>,
    pub last_resolved: Option<DateTime<Utc>>,
}

#[schema]
pub struct IssueMatches {
    pub query: String,
    pub issues: Vec<IssueDetail>,
    pub truncated: bool,
}

#[schema]
pub struct IssueDetail {
    pub id: String,
    pub state: Option<String>,
    pub service: Option<String>,
    pub error_type: Option<String>,
    pub error_message: Option<String>,
    pub location: Option<String>,
    pub first_seen: Option<DateTime<Utc>>,
    pub last_seen: Option<DateTime<Utc>>,
    pub first_seen_version: Option<String>,
    pub last_seen_version: Option<String>,
    pub count: Option<u64>,
    pub impacted_users: Option<u64>,
}

fn everything() -> String {
    "*".to_owned()
}

fn now() -> Moment {
    Moment::Now
}

fn an_hour_ago() -> Moment {
    Moment::Ago(1, Unit::Hours)
}

fn a_day_ago() -> Moment {
    Moment::Ago(1, Unit::Days)
}

fn ten() -> usize {
    10
}

fn twenty() -> usize {
    20
}
