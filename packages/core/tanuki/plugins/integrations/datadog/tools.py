from typing import ClassVar

from tanuki.plugins.integrations.datadog import summary
from tanuki.plugins.integrations.datadog.client import DatadogApi
from tanuki.plugins.integrations.datadog.schema import (
    PLUGIN_NAME,
    DatadogBotSettings,
    DatadogCounts,
    DatadogIssue,
    DatadogIssueRead,
    DatadogIssues,
    DatadogIssueSearch,
    DatadogLogAggregate,
    DatadogLogs,
    DatadogLogSearch,
    DatadogMetricQuery,
    DatadogMonitorDetail,
    DatadogMonitorRead,
    DatadogMonitors,
    DatadogMonitorSearch,
    DatadogSpans,
    DatadogSpanSearch,
    DatadogTimeseries,
    DatadogTrace,
    DatadogTraceRead,
)
from tanuki.tools.base import Tool, tool

SERIES_LIMIT = 10


class DatadogTool(Tool):
    external_write = False
    plugin: ClassVar[str] = PLUGIN_NAME

    def __init__(self, api: DatadogApi, defaults: DatadogBotSettings) -> None:
        self.api = api
        self.defaults = defaults

    @tool(
        "Search Datadog logs, newest first. Returns trimmed messages, status and key attributes; "
        "truncated is true when more logs matched."
    )
    async def datadog_search_logs(self, search: DatadogLogSearch) -> DatadogLogs:
        query = self._scoped(query=search.query)
        found = await self.api.search_logs(
            query=query, start=search.start, end=search.end, limit=search.limit
        )
        logs, clipped = summary.fit(items=[summary.log(entry=entry) for entry in found.data])

        return DatadogLogs(
            query=query,
            logs=logs,
            truncated=clipped or found.meta.page.after is not None,
            warnings=summary.warnings(meta=found.meta),
        )

    @tool("Count Datadog logs matching a query, grouped by a facet, largest groups first.")
    async def datadog_count_logs(self, aggregate: DatadogLogAggregate) -> DatadogCounts:
        query = self._scoped(query=aggregate.query)
        found = await self.api.aggregate_logs(
            query=query,
            start=aggregate.start,
            end=aggregate.end,
            facet=aggregate.facet,
            limit=aggregate.limit,
        )

        return DatadogCounts(
            query=query,
            facet=aggregate.facet,
            buckets=[summary.bucket(entry=entry, facet=aggregate.facet) for entry in found.data.buckets],
            warnings=summary.warnings(meta=found.meta),
        )

    @tool(
        "Search indexed APM spans, newest first. Returns service, resource, duration, trace_id and key "
        "attributes; truncated is true when more spans matched."
    )
    async def datadog_search_spans(self, search: DatadogSpanSearch) -> DatadogSpans:
        query = self._scoped(query=search.query)
        found = await self.api.search_spans(
            query=query, start=search.start, end=search.end, limit=search.limit
        )
        spans, clipped = summary.fit(items=[summary.span(entry=entry) for entry in found.data])

        return DatadogSpans(
            query=query,
            spans=spans,
            truncated=clipped or found.meta.page.after is not None,
            warnings=summary.warnings(meta=found.meta),
        )

    @tool(
        "Read an APM trace by ID. Large traces keep error spans, their parents and the slowest spans; "
        "truncated says when spans were left out."
    )
    async def datadog_read_trace(self, target: DatadogTraceRead) -> DatadogTrace:
        found = await self.api.get_trace(trace_id=target.trace_id)
        values = found.data.attributes
        return summary.trace(trace_id=target.trace_id, spans=values.spans, truncated=values.is_truncated)

    @tool(
        "Query a Datadog metric over time. Returns each series' min, max, average and last value with "
        "points averaged down to the requested count."
    )
    async def datadog_query_metric(self, metric: DatadogMetricQuery) -> DatadogTimeseries:
        found = await self.api.query_metrics(query=metric.query, start=metric.start, end=metric.end)

        if found.status == "error" or found.error is not None:
            return DatadogTimeseries(
                query=metric.query, series=[], truncated=False, error=found.error or "the query failed"
            )

        return DatadogTimeseries(
            query=metric.query,
            series=[
                summary.series(entry=entry, points=metric.points) for entry in found.series[:SERIES_LIMIT]
            ],
            truncated=len(found.series) > SERIES_LIMIT,
            error=None,
        )

    @tool("Search Datadog monitors with their current state, such as 'status:alert' for those firing now.")
    async def datadog_search_monitors(self, search: DatadogMonitorSearch) -> DatadogMonitors:
        found = await self.api.search_monitors(query=search.query, limit=search.limit)
        total = found.metadata.total_count
        monitors, clipped = summary.fit(items=[summary.monitor_item(entry=entry) for entry in found.monitors])

        return DatadogMonitors(
            query=search.query,
            total=total,
            monitors=monitors,
            truncated=clipped or (total is not None and total > len(found.monitors)),
        )

    @tool("Read a Datadog monitor by ID: its query, message and the state of each group, failing ones first.")
    async def datadog_read_monitor(self, target: DatadogMonitorRead) -> DatadogMonitorDetail:
        return summary.monitor_detail(entry=await self.api.get_monitor(monitor_id=target.monitor_id))

    @tool(
        "Search Datadog Error Tracking issues, most frequent first, with their counts and where they occur."
    )
    async def datadog_search_errors(self, search: DatadogIssueSearch) -> DatadogIssues:
        query = self._scoped(query=search.query)
        found = await self.api.search_issues(query=query, start=search.start, end=search.end)
        counts = {result.id: result.attributes for result in found.data}
        issues = {entry.id: entry for entry in found.included if entry.type == "issue"}
        ordered = [issues[result.id] for result in found.data if result.id in issues]
        kept, clipped = summary.fit(
            items=[
                summary.issue(entry=entry, counts=counts.get(entry.id)) for entry in ordered[: search.limit]
            ]
        )

        return DatadogIssues(query=query, issues=kept, truncated=clipped or len(ordered) > search.limit)

    @tool("Read a Datadog Error Tracking issue by ID.")
    async def datadog_read_error(self, target: DatadogIssueRead) -> DatadogIssue:
        found = await self.api.get_issue(issue_id=target.issue_id)
        return summary.issue(entry=found.data, counts=None)

    def _scoped(self, query: str) -> str:
        return summary.scope_query(query=query, service=self.defaults.service, env=self.defaults.env)
