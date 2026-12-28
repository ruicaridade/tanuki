use std::collections::HashMap;

use tanuki_plugin::{Refusal, Result, Tool, ToolAnswer, ToolCall, tool};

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

const SEARCH_LOGS: &str = "datadog_search_logs";
const COUNT_LOGS: &str = "datadog_count_logs";
const SEARCH_SPANS: &str = "datadog_search_spans";
const READ_TRACE: &str = "datadog_read_trace";
const QUERY_METRIC: &str = "datadog_query_metric";
const SEARCH_MONITORS: &str = "datadog_search_monitors";
const READ_MONITOR: &str = "datadog_read_monitor";
const SEARCH_ERRORS: &str = "datadog_search_errors";
const READ_ERROR: &str = "datadog_read_error";

const SERIES_LIMIT: usize = 10;

pub fn list() -> Vec<Tool> {
    vec![
        tool::<LogSearch>(
            SEARCH_LOGS,
            "Search Datadog logs, newest first. Returns trimmed messages, status and key attributes; \
            truncated is true when more logs matched.",
        ),
        tool::<LogCount>(
            COUNT_LOGS,
            "Count Datadog logs matching a query, grouped by a facet, largest groups first.",
        ),
        tool::<SpanSearch>(
            SEARCH_SPANS,
            "Search indexed APM spans, newest first. Returns service, resource, duration, trace_id and key \
            attributes; truncated is true when more spans matched.",
        ),
        tool::<TraceRead>(
            READ_TRACE,
            "Read an APM trace by ID. Large traces keep error spans, their parents and the slowest spans; \
            truncated says when spans were left out.",
        ),
        tool::<MetricQuery>(
            QUERY_METRIC,
            "Query a Datadog metric over time. Returns each series' min, max, average and last value with \
            points averaged down to the requested count.",
        ),
        tool::<MonitorSearch>(
            SEARCH_MONITORS,
            "Search Datadog monitors with their current state, such as 'status:alert' for those firing now.",
        ),
        tool::<MonitorRead>(
            READ_MONITOR,
            "Read a Datadog monitor by ID: its query, message and the state of each group, failing ones first.",
        ),
        tool::<IssueSearch>(
            SEARCH_ERRORS,
            "Search Datadog Error Tracking issues, most frequent first, with their counts and where they occur.",
        ),
        tool::<IssueRead>(READ_ERROR, "Read a Datadog Error Tracking issue by ID."),
    ]
}

pub struct DatadogTools {
    api: DatadogApi,
    defaults: DatadogBotSettings,
}

impl DatadogTools {
    pub fn new(api: DatadogApi, defaults: DatadogBotSettings) -> Self {
        Self { api, defaults }
    }

    pub async fn call(&self, call: &ToolCall) -> Result<ToolAnswer> {
        match call.name.as_str() {
            SEARCH_LOGS => ToolAnswer::new(&self.search_logs(call.read()?).await?),
            COUNT_LOGS => ToolAnswer::new(&self.count_logs(call.read()?).await?),
            SEARCH_SPANS => ToolAnswer::new(&self.search_spans(call.read()?).await?),
            READ_TRACE => ToolAnswer::new(&self.read_trace(call.read()?).await?),
            QUERY_METRIC => ToolAnswer::new(&self.query_metric(call.read()?).await?),
            SEARCH_MONITORS => ToolAnswer::new(&self.search_monitors(call.read()?).await?),
            READ_MONITOR => ToolAnswer::new(&self.read_monitor(call.read()?).await?),
            SEARCH_ERRORS => ToolAnswer::new(&self.search_errors(call.read()?).await?),
            READ_ERROR => ToolAnswer::new(&self.read_error(call.read()?).await?),
            name => Err(Refusal::refused(format!("no tool is named {name:?}"))),
        }
    }

    async fn search_logs(&self, search: LogSearch) -> Result<LogMatches> {
        let query = self.defaults.scope(&search.query)?;
        let window = Window::between(search.start, search.end);
        let found = self.api.search_logs(&query, window, search.limit).await?;
        let more = found.meta.page.after.is_some();
        let (logs, clipped) = fit(found.data.into_iter().map(LogDetail::from).collect())?;

        Ok(LogMatches { query, logs, truncated: clipped || more, warnings: found.meta.warnings() })
    }

    async fn count_logs(&self, count: LogCount) -> Result<LogCounts> {
        let query = self.defaults.scope(&count.query)?;
        let window = Window::between(count.start, count.end);
        let found = self.api.count_logs(&query, window, &count.facet, count.limit).await?;
        let buckets = found.data.buckets.iter().map(|bucket| LogBucket::new(bucket, &count.facet)).collect();

        Ok(LogCounts { query, facet: count.facet, buckets, warnings: found.meta.warnings() })
    }

    async fn search_spans(&self, search: SpanSearch) -> Result<SpanMatches> {
        let query = self.defaults.scope(&search.query)?;
        let window = Window::between(search.start, search.end);
        let found = self.api.search_spans(&query, window, search.limit).await?;
        let more = found.meta.page.after.is_some();
        let (spans, clipped) = fit(found.data.into_iter().map(SpanDetail::from).collect())?;

        Ok(SpanMatches { query, spans, truncated: clipped || more, warnings: found.meta.warnings() })
    }

    async fn read_trace(&self, target: TraceRead) -> Result<TraceDetail> {
        let found = self.api.get_trace(&target.trace_id).await?;
        trace::summarize(target.trace_id, found.attributes)
    }

    async fn query_metric(&self, metric: MetricQuery) -> Result<MetricResult> {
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

    async fn search_monitors(&self, search: MonitorSearch) -> Result<MonitorMatches> {
        let found = self.api.search_monitors(&search.query, search.limit).await?;
        let total = found.metadata.total_count;
        let more = total.is_some_and(|total| total > found.monitors.len());
        let (monitors, clipped) = fit(found.monitors.into_iter().map(MonitorListItem::from).collect())?;

        Ok(MonitorMatches { query: search.query, total, monitors, truncated: clipped || more })
    }

    async fn read_monitor(&self, target: MonitorRead) -> Result<MonitorDetail> {
        Ok(self.api.get_monitor(target.monitor_id).await?.into())
    }

    async fn search_errors(&self, search: IssueSearch) -> Result<IssueMatches> {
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

    async fn read_error(&self, target: IssueRead) -> Result<IssueDetail> {
        Ok(IssueDetail::new(self.api.get_issue(&target.issue_id).await?, Counts::default()))
    }
}
