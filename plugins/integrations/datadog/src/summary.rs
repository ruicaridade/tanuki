use std::cmp::Reverse;
use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::Value;
use tanuki_plugin::{Refusal, Result};

use crate::answers::{
    Bucket, Counts, Issue, JsonObject, Log, Meta, Monitor, MonitorGroup, MonitorSummary, Point, Series, Span,
    Unit, Warning,
};
use crate::schema::{
    IssueDetail, LogBucket, LogDetail, MonitorDetail, MonitorGroupDetail, MonitorListItem, SeriesDetail,
    SpanDetail,
};

pub const OUTPUT_BUDGET: usize = 30_000;
pub const VALUE_LIMIT: usize = 200;
const MESSAGE_LIMIT: usize = 800;
const STACK_LIMIT: usize = 1200;
const TAG_LIMIT: usize = 15;
const ATTRIBUTE_LIMIT: usize = 20;
const GROUP_LIMIT: usize = 20;
const HEALTHY: &str = "OK";
const STACKS: [&str; 2] = ["error.stack", "exception.stacktrace"];
const TELLING: [&str; 9] =
    ["error", "exception", "http", "trace_id", "dd.trace_id", "span_id", "logger", "db", "duration"];

pub fn fit<T: Serialize>(mut items: Vec<T>) -> Result<(Vec<T>, bool)> {
    let mut used = 0;

    for index in 0..items.len() {
        used += size(&items[index])?;

        if used > OUTPUT_BUDGET && index > 0 {
            items.truncate(index);
            return Ok((items, true));
        }
    }

    Ok((items, false))
}

pub fn size(item: &impl Serialize) -> Result<usize> {
    Ok(serde_json::to_string(item).map_err(Refusal::permanent)?.len())
}

pub fn clip(text: &str, limit: usize) -> String {
    match text.char_indices().nth(limit) {
        None => text.to_owned(),
        Some(_) => text.chars().take(limit - 1).chain(['…']).collect(),
    }
}

pub fn attributes(values: JsonObject, more: JsonObject) -> BTreeMap<String, String> {
    let mut flat = Vec::new();
    flatten("", values.into_iter().chain(more).collect(), &mut flat);
    flat.sort_by_key(|(name, _)| !TELLING.iter().any(|prefix| name.starts_with(prefix)));

    flat.into_iter()
        .take(ATTRIBUTE_LIMIT)
        .map(|(name, value)| {
            let stack = STACKS.iter().any(|suffix| name.ends_with(suffix));
            let value = clip(&value, if stack { STACK_LIMIT } else { VALUE_LIMIT });
            (name, value)
        })
        .collect()
}

fn flatten(prefix: &str, values: JsonObject, flat: &mut Vec<(String, String)>) {
    for (key, value) in values {
        if key.starts_with('_') {
            continue;
        }

        let name = format!("{prefix}{key}");

        match value {
            Value::Null => {}
            Value::Object(nested) => flatten(&format!("{name}."), nested, flat),
            Value::String(text) => flat.push((name, text)),
            other => flat.push((name, other.to_string())),
        }
    }
}

fn tags(mut tags: Vec<String>) -> Vec<String> {
    tags.truncate(TAG_LIMIT);
    tags
}

fn seconds(timestamp: Option<i64>) -> Option<DateTime<Utc>> {
    DateTime::from_timestamp_secs(timestamp?)
}

fn milliseconds(timestamp: Option<i64>) -> Option<DateTime<Utc>> {
    DateTime::from_timestamp_millis(timestamp?)
}

impl Meta {
    pub fn warnings(self) -> Vec<String> {
        let timed_out = self.status.as_deref() == Some("timeout");
        let partial = timed_out.then(|| "the query timed out, so results are partial".to_owned());

        self.warnings.into_iter().map(String::from).chain(partial).collect()
    }
}

impl From<Warning> for String {
    fn from(Warning { title, detail }: Warning) -> Self {
        let parts: Vec<String> = title.into_iter().chain(detail).collect();
        clip(&parts.join(": "), VALUE_LIMIT)
    }
}

impl From<Log> for LogDetail {
    fn from(Log { attributes: log }: Log) -> Self {
        Self {
            timestamp: log.timestamp,
            status: log.status,
            service: log.service,
            host: log.host,
            message: clip(&log.message.unwrap_or_default(), MESSAGE_LIMIT),
            attributes: attributes(log.attributes, JsonObject::new()),
            tags: tags(log.tags),
        }
    }
}

impl LogBucket {
    pub fn new(bucket: &Bucket, facet: &str) -> Self {
        Self {
            value: match bucket.by.get(facet) {
                None | Some(Value::Null) => "(missing)".to_owned(),
                Some(Value::String(value)) => value.clone(),
                Some(value) => value.to_string(),
            },
            count: bucket.computes.values().next().and_then(Value::as_f64).unwrap_or_default(),
        }
    }
}

impl From<Span> for SpanDetail {
    fn from(Span { attributes: span }: Span) -> Self {
        let duration = span.end_timestamp.zip(span.start_timestamp).map(|(end, start)| end - start);

        Self {
            trace_id: span.trace_id,
            span_id: span.span_id,
            parent_id: span.parent_id,
            service: span.service,
            resource: span.resource_name,
            kind: span.kind,
            env: span.env,
            start: span.start_timestamp,
            duration_ms: duration.map(|duration| duration.as_seconds_f64() * 1000.0),
            attributes: attributes(span.attributes, span.custom),
        }
    }
}

impl SeriesDetail {
    pub fn new(series: Series, points: usize) -> Self {
        let values: Vec<f64> = series.pointlist.iter().filter_map(|point| point.1).collect();
        let unit = series.unit.into_iter().flatten().flatten().next();
        let chunk = series.pointlist.len().div_ceil(points).max(1);
        let starts: Vec<f64> = series.pointlist.iter().step_by(chunk).map(|point| point.0).collect();

        Self {
            metric: series.metric,
            scope: series.scope,
            unit: unit.and_then(|Unit { short_name, name }| short_name.or(name)),
            interval_seconds: starts.get(1).map(|second| (second - starts[0]) / 1000.0),
            minimum: values.iter().copied().reduce(f64::min),
            maximum: values.iter().copied().reduce(f64::max),
            average: average(&values),
            last: values.last().copied(),
            points: series.pointlist.chunks(chunk).filter_map(downsample).collect(),
        }
    }
}

fn downsample(points: &[Point]) -> Option<(DateTime<Utc>, Option<f64>)> {
    let values: Vec<f64> = points.iter().filter_map(|point| point.1).collect();
    let start = milliseconds(points.first().map(|point| point.0 as i64))?;

    Some((start, average(&values)))
}

fn average(values: &[f64]) -> Option<f64> {
    (!values.is_empty()).then(|| values.iter().sum::<f64>() / values.len() as f64)
}

impl From<MonitorSummary> for MonitorListItem {
    fn from(monitor: MonitorSummary) -> Self {
        Self {
            id: monitor.id,
            name: monitor.name,
            status: monitor.status,
            kind: monitor.kind,
            query: monitor.query.map(|query| clip(&query, VALUE_LIMIT)),
            tags: tags(monitor.tags),
            last_triggered: seconds(monitor.last_triggered_ts),
        }
    }
}

impl From<Monitor> for MonitorDetail {
    fn from(monitor: Monitor) -> Self {
        let mut groups: Vec<(String, MonitorGroup)> = monitor.state.groups.into_iter().collect();
        let groups_truncated = groups.len() > GROUP_LIMIT;
        groups.sort_by_key(|(_, group)| {
            (group.status.as_deref() == Some(HEALTHY), Reverse(group.last_triggered_ts))
        });

        Self {
            id: monitor.id,
            name: monitor.name,
            kind: monitor.kind,
            status: monitor.overall_state,
            query: clip(&monitor.query, MESSAGE_LIMIT),
            message: clip(&monitor.message, MESSAGE_LIMIT),
            priority: monitor.priority,
            tags: tags(monitor.tags),
            groups: groups.into_iter().take(GROUP_LIMIT).map(MonitorGroupDetail::from).collect(),
            groups_truncated,
        }
    }
}

impl From<(String, MonitorGroup)> for MonitorGroupDetail {
    fn from((key, group): (String, MonitorGroup)) -> Self {
        Self {
            name: group.name.unwrap_or(key),
            status: group.status,
            last_triggered: seconds(group.last_triggered_ts),
            last_resolved: seconds(group.last_resolved_ts),
        }
    }
}

impl IssueDetail {
    pub fn new(Issue { id, attributes: issue, .. }: Issue, counts: Counts) -> Self {
        let place = [issue.file_path, issue.function_name].into_iter().flatten();
        let place: Vec<String> = place.filter(|part| !part.is_empty()).collect();

        Self {
            id,
            state: issue.state,
            service: issue.service,
            error_type: issue.error_type,
            error_message: issue.error_message.map(|message| clip(&message, MESSAGE_LIMIT)),
            location: (!place.is_empty()).then(|| place.join(":")),
            first_seen: milliseconds(issue.first_seen),
            last_seen: milliseconds(issue.last_seen),
            first_seen_version: issue.first_seen_version,
            last_seen_version: issue.last_seen_version,
            count: counts.total_count,
            impacted_users: counts.impacted_users,
        }
    }
}
