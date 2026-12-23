use std::collections::HashMap;

use tanuki::prelude::*;

use crate::answers::Counts;
use crate::client::{DatadogApi, Window};
use crate::connection::DatadogBotSettings;
use crate::schema::{
    IssueDetail, IssueMatches, IssueRead, IssueSearch, LogBucket, LogCount, LogCounts, LogDetail, LogMatches,
    LogSearch, MetricQuery, MetricResult, MonitorDetail, MonitorListItem, MonitorMatches, MonitorRead,
    MonitorSearch, SeriesDetail, SpanDetail, SpanMatches, SpanSearch, TraceDetail, TraceRead,
};
use crate::summary::fit;
use crate::trace;

const SERIES_LIMIT: usize = 10;

pub struct DatadogTool {
    api: DatadogApi,
    defaults: DatadogBotSettings,
}

#[tools("datadog", external_write = false)]
impl DatadogTool {
    pub fn new(api: DatadogApi, defaults: DatadogBotSettings) -> Self {
        Self { api, defaults }
    }

    #[tool(
        "Search Datadog logs, newest first. Returns trimmed messages, status and key attributes; \
        truncated is true when more logs matched."
    )]
    async fn datadog_search_logs(&self, search: LogSearch) -> Result<LogMatches> {
        let query = self.defaults.scope(&search.query)?;
        let window = Window::between(search.start, search.end);
        let found = self.api.search_logs(&query, window, search.limit).await?;
        let more = found.meta.page.after.is_some();
        let (logs, clipped) = fit(found.data.into_iter().map(LogDetail::from).collect())?;

        Ok(LogMatches { query, logs, truncated: clipped || more, warnings: found.meta.warnings() })
    }

    #[tool("Count Datadog logs matching a query, grouped by a facet, largest groups first.")]
    async fn datadog_count_logs(&self, count: LogCount) -> Result<LogCounts> {
        let query = self.defaults.scope(&count.query)?;
        let window = Window::between(count.start, count.end);
        let found = self.api.count_logs(&query, window, &count.facet, count.limit).await?;
        let buckets = found.data.buckets.iter().map(|bucket| LogBucket::new(bucket, &count.facet)).collect();

        Ok(LogCounts { query, facet: count.facet.into_inner(), buckets, warnings: found.meta.warnings() })
    }

    #[tool(
        "Search indexed APM spans, newest first. Returns service, resource, duration, trace_id and key \
        attributes; truncated is true when more spans matched."
    )]
    async fn datadog_search_spans(&self, search: SpanSearch) -> Result<SpanMatches> {
        let query = self.defaults.scope(&search.query)?;
        let window = Window::between(search.start, search.end);
        let found = self.api.search_spans(&query, window, search.limit).await?;
        let more = found.meta.page.after.is_some();
        let (spans, clipped) = fit(found.data.into_iter().map(SpanDetail::from).collect())?;

        Ok(SpanMatches { query, spans, truncated: clipped || more, warnings: found.meta.warnings() })
    }

    #[tool(
        "Read an APM trace by ID. Large traces keep error spans, their parents and the slowest spans; \
        truncated says when spans were left out."
    )]
    async fn datadog_read_trace(&self, target: TraceRead) -> Result<TraceDetail> {
        let found = self.api.get_trace(&target.trace_id).await?;
        trace::summarize(target.trace_id, found.attributes)
    }

    #[tool(
        "Query a Datadog metric over time. Returns each series' min, max, average and last value with \
        points averaged down to the requested count."
    )]
    async fn datadog_query_metric(&self, metric: MetricQuery) -> Result<MetricResult> {
        let window = Window::between(metric.start, metric.end);
        let mut found = self.api.query_metrics(&metric.query, window).await?;

        if found.error.is_some() || found.status.as_deref() == Some("error") {
            let error = found.error.filter(|error| !error.is_empty());
            let error = Some(error.unwrap_or_else(|| "the query failed".to_owned()));
            return Ok(MetricResult { query: metric.query, series: Vec::new(), truncated: false, error });
        }

        let truncated = found.series.len() > SERIES_LIMIT;
        found.series.truncate(SERIES_LIMIT);
        let series = found.series.into_iter().map(|series| SeriesDetail::new(series, metric.points));

        Ok(MetricResult { query: metric.query, series: series.collect(), truncated, error: None })
    }

    #[tool("Search Datadog monitors with their current state, such as 'status:alert' for those firing now.")]
    async fn datadog_search_monitors(&self, search: MonitorSearch) -> Result<MonitorMatches> {
        let found = self.api.search_monitors(&search.query, search.limit).await?;
        let total = found.metadata.total_count;
        let more = total.is_some_and(|total| total > found.monitors.len());
        let (monitors, clipped) = fit(found.monitors.into_iter().map(MonitorListItem::from).collect())?;

        Ok(MonitorMatches { query: search.query, total, monitors, truncated: clipped || more })
    }

    #[tool(
        "Read a Datadog monitor by ID: its query, message and the state of each group, failing ones first."
    )]
    async fn datadog_read_monitor(&self, target: MonitorRead) -> Result<MonitorDetail> {
        Ok(self.api.get_monitor(target.monitor_id).await?.into())
    }

    #[tool(
        "Search Datadog Error Tracking issues, most frequent first, with their counts and where they occur."
    )]
    async fn datadog_search_errors(&self, search: IssueSearch) -> Result<IssueMatches> {
        let query = self.defaults.scope(&search.query)?;
        let window = Window::between(search.start, search.end);
        let found = self.api.search_issues(&query, window).await?;
        let mut issues: HashMap<String, _> = found
            .issues
            .into_iter()
            .filter(|issue| issue.kind == "issue")
            .map(|issue| (issue.id.clone(), issue))
            .collect();
        let mut ranked: Vec<IssueDetail> = found
            .counts
            .into_iter()
            .filter_map(|count| Some(IssueDetail::new(issues.remove(&count.id)?, count.attributes)))
            .collect();

        let more = ranked.len() > search.limit;
        ranked.truncate(search.limit);
        let (issues, clipped) = fit(ranked)?;

        Ok(IssueMatches { query, issues, truncated: clipped || more })
    }

    #[tool("Read a Datadog Error Tracking issue by ID.")]
    async fn datadog_read_error(&self, target: IssueRead) -> Result<IssueDetail> {
        Ok(IssueDetail::new(self.api.get_issue(&target.issue_id).await?, Counts::default()))
    }
}
