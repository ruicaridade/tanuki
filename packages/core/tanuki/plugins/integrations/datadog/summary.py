import json
import re
from collections.abc import Iterator, Mapping, Sequence
from datetime import UTC, datetime
from statistics import fmean

from pydantic import JsonValue

from tanuki.plugins.integrations.datadog.schema import (
    DatadogBucket,
    DatadogIssue,
    DatadogLog,
    DatadogMonitorDetail,
    DatadogMonitorGroup,
    DatadogMonitorItem,
    DatadogSeries,
    DatadogSpan,
    DatadogTrace,
    DatadogTraceSpan,
    IssueEntry,
    IssueSearchCounts,
    LogEntry,
    LogsBucket,
    LogsMeta,
    MetricSeries,
    Monitor,
    MonitorSearchResult,
    SpanEntry,
    TraceSpan,
)
from tanuki.schema.base import Schema

MILLISECONDS = 1000
NANOSECONDS_PER_MILLISECOND = 1_000_000
MESSAGE_LIMIT = 800
STACK_LIMIT = 1200
VALUE_LIMIT = 200
TAG_LIMIT = 15
ATTRIBUTE_LIMIT = 20
OUTPUT_BUDGET = 30_000
TRACE_SPAN_LIMIT = 60
GROUP_LIMIT = 20
LONG_VALUES = ("error.stack", "exception.stacktrace")
PRIORITY_PREFIXES = (
    "error",
    "exception",
    "http",
    "trace_id",
    "dd.trace_id",
    "span_id",
    "logger",
    "db",
    "duration",
)
HEALTHY = "OK"
LITERALS = re.compile(r'\\.|"(?:[^"\\]|\\.)*"?')
ELLIPSIS = "…"


def scope_query(query: str, service: str | None, env: str | None) -> str:
    stripped = query.strip()
    unquoted = LITERALS.sub(" ", stripped)
    added = [
        f'{name}:"{value}"'
        for name, value in (("service", service), ("env", env))
        if value is not None and re.search(rf"(?<![\w@./]){name}:", unquoted) is None
    ]

    if not added:
        return stripped or "*"

    if stripped in {"", "*"}:
        return " ".join(added)

    return " ".join([*added, f"({stripped})"])


def fit[Item: Schema](items: Sequence[Item], budget: int = OUTPUT_BUDGET) -> tuple[list[Item], bool]:
    kept: list[Item] = []
    used = 0

    for item in items:
        used += len(item.model_dump_json())

        if used > budget and kept:
            return kept, True

        kept.append(item)

    return kept, False


def warnings(meta: LogsMeta) -> list[str]:
    found = [_clip(f"{warning.title}: {warning.detail}", VALUE_LIMIT) for warning in meta.warnings]
    return [*found, "the query timed out, so results are partial"] if meta.status == "timeout" else found


def log(entry: LogEntry) -> DatadogLog:
    values = entry.attributes
    return DatadogLog(
        timestamp=values.timestamp,
        status=values.status,
        service=values.service,
        host=values.host,
        message=_clip(values.message or "", MESSAGE_LIMIT),
        attributes=attributes(values=values.attributes),
        tags=values.tags[:TAG_LIMIT],
    )


def bucket(entry: LogsBucket, facet: str) -> DatadogBucket:
    value = entry.by.get(facet)
    count = next(iter(entry.computes.values()), 0)
    return DatadogBucket(
        value="(missing)" if value is None else str(value),
        count=count if isinstance(count, int | float) else 0,
    )


def span(entry: SpanEntry) -> DatadogSpan:
    values = entry.attributes
    started = values.start_timestamp
    ended = values.end_timestamp
    return DatadogSpan(
        trace_id=values.trace_id,
        span_id=values.span_id,
        parent_id=values.parent_id,
        service=values.service,
        resource=values.resource_name,
        type=values.type,
        env=values.env,
        start=started,
        duration_ms=None
        if started is None or ended is None
        else (ended - started).total_seconds() * MILLISECONDS,
        attributes=attributes(values={**values.attributes, **values.custom}),
    )


def trace(trace_id: str, spans: Sequence[TraceSpan], truncated: bool) -> DatadogTrace:
    if not spans:
        return DatadogTrace(
            trace_id=trace_id,
            span_count=0,
            error_count=0,
            services=[],
            duration_ms=0,
            spans=[],
            truncated=truncated,
        )

    origin = min(item.start_time for item in spans)
    finish = max(item.start_time + item.duration for item in spans)
    chosen = _important(spans=spans)
    kept, clipped = _fit_lineages(
        spans=chosen,
        built={
            item.span_id: DatadogTraceSpan(
                span_id=str(item.span_id),
                parent_id=str(item.parent_id),
                service=item.service,
                name=item.name,
                resource=_clip(item.resource, VALUE_LIMIT),
                type=item.type,
                error=bool(item.error),
                start_offset_ms=(item.start_time - origin) / NANOSECONDS_PER_MILLISECOND,
                duration_ms=item.duration / NANOSECONDS_PER_MILLISECOND,
                tags=attributes(values={**item.meta, **item.metrics}),
            )
            for item in chosen
        },
    )
    return DatadogTrace(
        trace_id=trace_id,
        span_count=len(spans),
        error_count=sum(1 for item in spans if item.error),
        services=sorted({item.service for item in spans if item.service}),
        duration_ms=(finish - origin) / NANOSECONDS_PER_MILLISECOND,
        spans=sorted(kept, key=lambda item: item.start_offset_ms),
        truncated=truncated or clipped or len(chosen) < len(spans),
    )


def series(entry: MetricSeries, points: int) -> DatadogSeries:
    values = [value for _, value in entry.pointlist if value is not None]
    unit = next((unit for unit in entry.unit or [] if unit is not None), None)
    return DatadogSeries(
        metric=entry.metric,
        scope=entry.scope,
        unit=None if unit is None else unit.short_name or unit.name,
        interval_seconds=_interval(pointlist=entry.pointlist, points=points),
        minimum=min(values, default=None),
        maximum=max(values, default=None),
        average=fmean(values) if values else None,
        last=values[-1] if values else None,
        points=list(_downsample(pointlist=entry.pointlist, points=points)),
    )


def monitor_item(entry: MonitorSearchResult) -> DatadogMonitorItem:
    return DatadogMonitorItem(
        id=entry.id,
        name=entry.name,
        status=entry.status,
        type=entry.type,
        query=None if entry.query is None else _clip(entry.query, VALUE_LIMIT),
        tags=entry.tags[:TAG_LIMIT],
        last_triggered=_seconds(value=entry.last_triggered_ts),
    )


def monitor_detail(entry: Monitor) -> DatadogMonitorDetail:
    groups = sorted(
        entry.state.groups.items(),
        key=lambda pair: (pair[1].status == HEALTHY, -(pair[1].last_triggered_ts or 0)),
    )
    return DatadogMonitorDetail(
        id=entry.id,
        name=entry.name,
        type=entry.type,
        status=entry.overall_state,
        query=_clip(entry.query, MESSAGE_LIMIT),
        message=_clip(entry.message, MESSAGE_LIMIT),
        priority=entry.priority,
        tags=entry.tags[:TAG_LIMIT],
        groups=[
            DatadogMonitorGroup(
                name=group.name or name,
                status=group.status,
                last_triggered=_seconds(value=group.last_triggered_ts),
                last_resolved=_seconds(value=group.last_resolved_ts),
            )
            for name, group in groups[:GROUP_LIMIT]
        ],
        groups_truncated=len(groups) > GROUP_LIMIT,
    )


def issue(entry: IssueEntry, counts: IssueSearchCounts | None) -> DatadogIssue:
    values = entry.attributes
    location = ":".join(
        part for part in (values.file_path, values.function_name) if part is not None and part != ""
    )
    return DatadogIssue(
        id=entry.id,
        state=values.state,
        service=values.service,
        error_type=values.error_type,
        error_message=None if values.error_message is None else _clip(values.error_message, MESSAGE_LIMIT),
        location=location or None,
        first_seen=_milliseconds(value=values.first_seen),
        last_seen=_milliseconds(value=values.last_seen),
        first_seen_version=values.first_seen_version,
        last_seen_version=values.last_seen_version,
        count=None if counts is None else counts.total_count,
        impacted_users=None if counts is None else counts.impacted_users,
    )


def attributes(values: Mapping[str, JsonValue]) -> dict[str, str]:
    flat = sorted(
        _flatten(values=values, prefix=""), key=lambda pair: not pair[0].startswith(PRIORITY_PREFIXES)
    )
    return {
        key: _clip(value, STACK_LIMIT if key.endswith(LONG_VALUES) else VALUE_LIMIT)
        for key, value in flat[:ATTRIBUTE_LIMIT]
    }


def _flatten(values: Mapping[str, JsonValue], prefix: str) -> Iterator[tuple[str, str]]:
    for key, value in values.items():
        if key.startswith("_"):
            continue

        name = f"{prefix}{key}"

        if isinstance(value, dict):
            yield from _flatten(values=value, prefix=f"{name}.")
        elif isinstance(value, str):
            yield name, value
        elif value is not None:
            yield name, json.dumps(value)


def _important(spans: Sequence[TraceSpan]) -> list[TraceSpan]:
    if len(spans) <= TRACE_SPAN_LIMIT:
        return list(spans)

    by_id = {item.span_id: item for item in spans}
    wanted: dict[int, TraceSpan] = {}

    for item in sorted(spans, key=_priority):
        chain: list[TraceSpan] = []
        cursor: TraceSpan | None = item

        while cursor is not None and cursor.span_id not in wanted and len(chain) < TRACE_SPAN_LIMIT:
            chain.append(cursor)
            cursor = by_id.get(cursor.parent_id)

        if len(wanted) + len(chain) > TRACE_SPAN_LIMIT:
            continue

        wanted.update((link.span_id, link) for link in chain)

    return list(wanted.values())


def _fit_lineages(
    spans: Sequence[TraceSpan], built: Mapping[int, DatadogTraceSpan]
) -> tuple[list[DatadogTraceSpan], bool]:
    parents = {item.span_id: item.parent_id for item in spans}
    kept: dict[int, DatadogTraceSpan] = {}
    used = 0
    clipped = False

    for item in sorted(spans, key=_priority):
        lineage: list[int] = []
        cursor = item.span_id

        while cursor in built and cursor not in kept and cursor not in lineage:
            lineage.append(cursor)
            cursor = parents[cursor]

        size = sum(len(built[span_id].model_dump_json()) for span_id in lineage)

        if kept and used + size > OUTPUT_BUDGET:
            clipped = True
            continue

        kept.update((span_id, built[span_id]) for span_id in lineage)
        used += size

    return list(kept.values()), clipped


def _priority(item: TraceSpan) -> tuple[bool, bool, int]:
    return not item.error, item.parent_id != 0, -item.duration


def _downsample(
    pointlist: Sequence[tuple[float, float | None]], points: int
) -> Iterator[tuple[datetime, float | None]]:
    if not pointlist:
        return

    size = _chunk(count=len(pointlist), points=points)

    for index in range(0, len(pointlist), size):
        chunk = pointlist[index : index + size]
        values = [value for _, value in chunk if value is not None]
        yield (
            datetime.fromtimestamp(chunk[0][0] / MILLISECONDS, tz=UTC),
            fmean(values) if values else None,
        )


def _interval(pointlist: Sequence[tuple[float, float | None]], points: int) -> float | None:
    size = _chunk(count=len(pointlist), points=points)

    if len(pointlist) <= size:
        return None

    return (pointlist[size][0] - pointlist[0][0]) / MILLISECONDS


def _chunk(count: int, points: int) -> int:
    return max(1, -(-count // points))


def _seconds(value: int | None) -> datetime | None:
    return None if value is None else datetime.fromtimestamp(value, tz=UTC)


def _milliseconds(value: int | None) -> datetime | None:
    return None if value is None else datetime.fromtimestamp(value / MILLISECONDS, tz=UTC)


def _clip(text: str, limit: int) -> str:
    return text if len(text) <= limit else text[: limit - 1] + ELLIPSIS
