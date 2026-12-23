use std::cmp::Reverse;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::iter::successors;

use tanuki::prelude::*;

use crate::answers::{TraceAttributes, TraceSpan};
use crate::schema::{TraceDetail, TraceId, TraceSpanDetail};
use crate::summary::{OUTPUT_BUDGET, VALUE_LIMIT, attributes, clip, size};

const SPAN_LIMIT: usize = 60;
const NANOSECONDS_PER_MILLISECOND: f64 = 1_000_000.0;

pub fn summarize(trace_id: TraceId, trace: TraceAttributes) -> Result<TraceDetail> {
    let TraceAttributes { spans, is_truncated } = trace;
    let start = spans.iter().map(|span| span.start).min().unwrap_or_default();
    let end = spans.iter().map(|span| span.start + span.duration).max().unwrap_or_default();
    let services: BTreeSet<&str> =
        spans.iter().map(|span| span.service.as_str()).filter(|service| !service.is_empty()).collect();

    let mut detail = TraceDetail {
        trace_id: trace_id.into_inner(),
        span_count: spans.len(),
        error_count: spans.iter().filter(|span| span.error != 0).count(),
        services: services.into_iter().map(str::to_owned).collect(),
        duration_ms: to_milliseconds(end - start),
        spans: select(spans, start)?,
        truncated: false,
    };
    detail.truncated = is_truncated || detail.spans.len() < detail.span_count;
    detail.spans.sort_by(|one, other| one.start_offset_ms.total_cmp(&other.start_offset_ms));

    Ok(detail)
}

fn select(mut spans: Vec<TraceSpan>, start: i64) -> Result<Vec<TraceSpanDetail>> {
    spans.sort_by_key(|span| (span.error == 0, span.parent_id != 0, Reverse(span.duration)));

    let by_id = spans.iter().map(|span| (span.id, span)).collect();
    let mut chosen = HashSet::new();
    let mut kept = Vec::new();
    let mut used = 0;

    for span in &spans {
        let lineage = lineage(span, &by_id, &chosen);

        if kept.len() + lineage.len() > SPAN_LIMIT {
            continue;
        }

        let details: Vec<_> = lineage.iter().map(|span| TraceSpanDetail::new(span, start)).collect();
        let size = size(&details)?;

        if !kept.is_empty() && used + size > OUTPUT_BUDGET {
            continue;
        }

        chosen.extend(lineage.iter().map(|span| span.id));
        kept.extend(details);
        used += size;
    }

    Ok(kept)
}

fn lineage<'a>(
    span: &'a TraceSpan,
    by_id: &HashMap<u64, &'a TraceSpan>,
    chosen: &HashSet<u64>,
) -> Vec<&'a TraceSpan> {
    let mut walked = HashSet::new();

    successors(Some(span), |child| by_id.get(&child.parent_id).copied())
        .take_while(|span| !chosen.contains(&span.id) && walked.insert(span.id))
        .take(SPAN_LIMIT)
        .collect()
}

fn to_milliseconds(nanoseconds: i64) -> f64 {
    nanoseconds as f64 / NANOSECONDS_PER_MILLISECOND
}

impl TraceSpanDetail {
    fn new(span: &TraceSpan, start: i64) -> Self {
        Self {
            span_id: span.id.to_string(),
            parent_id: span.parent_id.to_string(),
            service: span.service.clone(),
            name: span.name.clone(),
            resource: clip(&span.resource, VALUE_LIMIT),
            kind: span.kind.clone(),
            error: span.error != 0,
            start_offset_ms: to_milliseconds(span.start - start),
            duration_ms: to_milliseconds(span.duration),
            tags: attributes(span.meta.clone(), span.metrics.clone()),
        }
    }
}
