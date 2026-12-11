import re
from datetime import UTC, datetime, timedelta
from enum import StrEnum
from typing import Annotated

from pydantic import (
    AfterValidator,
    BaseModel,
    BeforeValidator,
    ConfigDict,
    Field,
    JsonValue,
    SecretStr,
    StringConstraints,
    WithJsonSchema,
)

from tanuki.lib.clock import utc_now
from tanuki.schema.base import Schema

PLUGIN_NAME = "datadog"
RELATIVE_TIME = re.compile(r"^now(?:-(\d{1,6})([smhdw]))?$")
MAXIMUM_TIME_LENGTH = 40
HEADER_SAFE = re.compile(r"[\x21-\x7e]+")
UNITS = {"s": "seconds", "m": "minutes", "h": "hours", "d": "days", "w": "weeks"}


class DatadogSite(StrEnum):
    US1 = "datadoghq.com"
    US3 = "us3.datadoghq.com"
    US5 = "us5.datadoghq.com"
    EU1 = "datadoghq.eu"
    AP1 = "ap1.datadoghq.com"
    AP2 = "ap2.datadoghq.com"
    UK1 = "uk1.datadoghq.com"
    GOV = "ddog-gov.com"


TagValue = Annotated[str, StringConstraints(pattern=r"^[A-Za-z0-9_.:/\-]{1,200}$")]


def _header_safe(value: SecretStr) -> SecretStr:
    if HEADER_SAFE.fullmatch(value.get_secret_value()) is None:
        raise ValueError("must be printable ASCII with no spaces")

    return value


HeaderSecret = Annotated[SecretStr, AfterValidator(_header_safe)]


class DatadogCredential(Schema):
    api_key: Annotated[HeaderSecret, Field(description="An API key of the Datadog organization")]
    application_key: Annotated[
        HeaderSecret,
        Field(description="An application key, ideally a service account's, scoped to read-only permissions"),
    ]


class DatadogSettings(Schema):
    site: Annotated[DatadogSite, Field(description="The Datadog site the organization is hosted on")] = (
        DatadogSite.US1
    )


class DatadogBotSettings(Schema):
    service: Annotated[
        TagValue | None, Field(description="Service the bot searches unless it names another")
    ] = None
    env: Annotated[
        TagValue | None, Field(description="Environment the bot searches unless it names another")
    ] = None


def _moment(value: object) -> object:
    if not isinstance(value, str) or len(value) > MAXIMUM_TIME_LENGTH:
        return value

    text = value.strip()

    if (relative := RELATIVE_TIME.match(text)) is not None:
        amount, unit = relative.groups()
        try:
            return utc_now() - (timedelta() if amount is None else timedelta(**{UNITS[unit]: int(amount)}))
        except OverflowError as error:
            raise ValueError("that relative time reaches too far back") from error

    try:
        parsed = datetime.fromisoformat(text)
    except ValueError as error:
        raise ValueError("use 'now', 'now-<n><s|m|h|d|w>' such as 'now-15m', or an ISO 8601 time") from error

    return parsed if parsed.tzinfo is not None else parsed.replace(tzinfo=UTC)


Moment = Annotated[
    datetime,
    BeforeValidator(_moment),
    WithJsonSchema(
        {
            "type": "string",
            "description": "'now', 'now-<n><s|m|h|d|w>' such as 'now-15m', or an ISO 8601 time",
        }
    ),
]
Query = Annotated[str, StringConstraints(max_length=2000)]


class DatadogWindow(Schema):
    start: Moment = Field(default="now-1h", validate_default=True)
    end: Moment = Field(default="now", validate_default=True)


class DatadogLogSearch(DatadogWindow):
    query: Annotated[
        Query, Field(description="Log search query, such as 'status:error @http.status_code:500 timeout'")
    ] = "*"
    limit: Annotated[int, Field(ge=1, le=50)] = 20


class DatadogLogAggregate(DatadogWindow):
    query: Annotated[Query, Field(description="Log search query to count over")] = "*"
    facet: Annotated[
        str,
        StringConstraints(min_length=1, max_length=200),
        Field(description="Facet to group counts by, such as 'status', 'service' or '@error.kind'"),
    ]
    limit: Annotated[int, Field(ge=1, le=50, description="How many top values to return")] = 10


class DatadogSpanSearch(DatadogWindow):
    query: Annotated[
        Query, Field(description="Span search query, such as 'status:error resource_name:\"GET /orders\"'")
    ] = "*"
    limit: Annotated[int, Field(ge=1, le=50)] = 20


class DatadogTraceRead(Schema):
    trace_id: Annotated[
        str,
        StringConstraints(pattern=r"^(?:[0-9a-fA-F]{1,32}|[0-9]{1,39})$"),
        Field(description="Trace ID as hex or decimal, as a span's trace_id shows it"),
    ]


class DatadogMetricQuery(DatadogWindow):
    query: Annotated[
        Query,
        Field(
            description="Metric query, such as "
            "'sum:trace.http.request.errors{service:web,env:prod} by {resource_name}.as_count()'"
        ),
    ]
    points: Annotated[int, Field(ge=2, le=60, description="Points to keep per series after downsampling")] = (
        20
    )


class DatadogMonitorSearch(Schema):
    query: Annotated[
        Query, Field(description="Monitor search query, such as 'status:alert' or 'service:web env:prod'")
    ] = ""
    limit: Annotated[int, Field(ge=1, le=50)] = 20


class DatadogMonitorRead(Schema):
    monitor_id: Annotated[int, Field(ge=1)]


class DatadogIssueSearch(DatadogWindow):
    query: Annotated[
        Query, Field(description="Error search query, such as 'service:web @error.type:TimeoutError'")
    ] = "*"
    start: Moment = Field(default="now-1d", validate_default=True)
    limit: Annotated[int, Field(ge=1, le=50)] = 20


class DatadogIssueRead(Schema):
    issue_id: Annotated[str, StringConstraints(pattern=r"^[A-Za-z0-9\-]{1,64}$")]


class DatadogLog(Schema):
    timestamp: datetime | None
    status: str | None
    service: str | None
    host: str | None
    message: str
    attributes: dict[str, str]
    tags: list[str]


class DatadogLogs(Schema):
    query: str
    logs: list[DatadogLog]
    truncated: bool
    warnings: list[str]


class DatadogBucket(Schema):
    value: str
    count: float


class DatadogCounts(Schema):
    query: str
    facet: str
    buckets: list[DatadogBucket]
    warnings: list[str]


class DatadogSpan(Schema):
    trace_id: str | None
    span_id: str | None
    parent_id: str | None
    service: str | None
    resource: str | None
    type: str | None
    env: str | None
    start: datetime | None
    duration_ms: float | None
    attributes: dict[str, str]


class DatadogSpans(Schema):
    query: str
    spans: list[DatadogSpan]
    truncated: bool
    warnings: list[str]


class DatadogTraceSpan(Schema):
    span_id: str
    parent_id: str
    service: str
    name: str
    resource: str
    type: str
    error: bool
    start_offset_ms: float
    duration_ms: float
    tags: dict[str, str]


class DatadogTrace(Schema):
    trace_id: str
    span_count: int
    error_count: int
    services: list[str]
    duration_ms: float
    spans: list[DatadogTraceSpan]
    truncated: bool


class DatadogSeries(Schema):
    metric: str | None
    scope: str | None
    unit: str | None
    interval_seconds: float | None
    minimum: float | None
    maximum: float | None
    average: float | None
    last: float | None
    points: list[tuple[datetime, float | None]]


class DatadogTimeseries(Schema):
    query: str
    series: list[DatadogSeries]
    truncated: bool
    error: str | None


class DatadogMonitorItem(Schema):
    id: int
    name: str
    status: str | None
    type: str | None
    query: str | None
    tags: list[str]
    last_triggered: datetime | None


class DatadogMonitors(Schema):
    query: str
    total: int | None
    monitors: list[DatadogMonitorItem]
    truncated: bool


class DatadogMonitorGroup(Schema):
    name: str
    status: str | None
    last_triggered: datetime | None
    last_resolved: datetime | None


class DatadogMonitorDetail(Schema):
    id: int
    name: str
    type: str | None
    status: str | None
    query: str
    message: str
    priority: int | None
    tags: list[str]
    groups: list[DatadogMonitorGroup]
    groups_truncated: bool


class DatadogIssue(Schema):
    id: str
    state: str | None
    service: str | None
    error_type: str | None
    error_message: str | None
    location: str | None
    first_seen: datetime | None
    last_seen: datetime | None
    first_seen_version: str | None
    last_seen_version: str | None
    count: int | None
    impacted_users: int | None


class DatadogIssues(Schema):
    query: str
    issues: list[DatadogIssue]
    truncated: bool


class DatadogPayload(BaseModel):
    model_config = ConfigDict(frozen=True, extra="ignore")


class LogsWarning(DatadogPayload):
    title: str | None = None
    detail: str | None = None


class ResponsePage(DatadogPayload):
    after: str | None = None


class LogsMeta(DatadogPayload):
    status: str | None = None
    page: ResponsePage = ResponsePage()
    warnings: list[LogsWarning] = []


class LogAttributes(DatadogPayload):
    timestamp: datetime | None = None
    status: str | None = None
    service: str | None = None
    host: str | None = None
    message: str | None = None
    tags: list[str] = []
    attributes: dict[str, JsonValue] = {}


class LogEntry(DatadogPayload):
    id: str | None = None
    attributes: LogAttributes = LogAttributes()


class LogsListResponse(DatadogPayload):
    data: list[LogEntry] = []
    meta: LogsMeta = LogsMeta()


class LogsBucket(DatadogPayload):
    by: dict[str, str | int | float | None] = {}
    computes: dict[str, JsonValue] = {}


class LogsAggregateData(DatadogPayload):
    buckets: list[LogsBucket] = []


class LogsAggregateResponse(DatadogPayload):
    data: LogsAggregateData = LogsAggregateData()
    meta: LogsMeta = LogsMeta()


class SpanAttributes(DatadogPayload):
    trace_id: str | None = None
    span_id: str | None = None
    parent_id: str | None = None
    service: str | None = None
    resource_name: str | None = None
    type: str | None = None
    env: str | None = None
    host: str | None = None
    start_timestamp: datetime | None = None
    end_timestamp: datetime | None = None
    attributes: dict[str, JsonValue] = {}
    custom: dict[str, JsonValue] = {}


class SpanEntry(DatadogPayload):
    id: str | None = None
    attributes: SpanAttributes = SpanAttributes()


class SpansListResponse(DatadogPayload):
    data: list[SpanEntry] = []
    meta: LogsMeta = LogsMeta()


class TraceSpan(DatadogPayload):
    span_id: Annotated[int, Field(alias="spanID")]
    parent_id: Annotated[int, Field(alias="parentID")]
    service: str = ""
    name: str = ""
    resource: str = ""
    type: str = ""
    error: int = 0
    start_time: Annotated[int, Field(alias="startTime")]
    duration: int
    meta: dict[str, str] = {}
    metrics: dict[str, float] = {}


class TraceAttributes(DatadogPayload):
    is_truncated: bool = False
    spans: list[TraceSpan] = []


class TraceData(DatadogPayload):
    id: str
    attributes: TraceAttributes


class TraceResponse(DatadogPayload):
    data: TraceData


class MetricUnit(DatadogPayload):
    short_name: str | None = None
    name: str | None = None


class MetricSeries(DatadogPayload):
    metric: str | None = None
    scope: str | None = None
    expression: str | None = None
    interval: float | None = None
    pointlist: list[tuple[float, float | None]] = []
    unit: list[MetricUnit | None] | None = None


class MetricsQueryResponse(DatadogPayload):
    status: str | None = None
    error: str | None = None
    series: list[MetricSeries] = []


class MonitorSearchResult(DatadogPayload):
    id: int
    name: str = ""
    status: str | None = None
    type: str | None = None
    query: str | None = None
    tags: list[str] = []
    last_triggered_ts: int | None = None


class MonitorSearchMetadata(DatadogPayload):
    total_count: int | None = None


class MonitorSearchResponse(DatadogPayload):
    monitors: list[MonitorSearchResult] = []
    metadata: MonitorSearchMetadata = MonitorSearchMetadata()


class MonitorStateGroup(DatadogPayload):
    name: str | None = None
    status: str | None = None
    last_triggered_ts: int | None = None
    last_resolved_ts: int | None = None


class MonitorState(DatadogPayload):
    groups: dict[str, MonitorStateGroup] = {}


class Monitor(DatadogPayload):
    id: int
    name: str = ""
    type: str | None = None
    overall_state: str | None = None
    query: str = ""
    message: str = ""
    priority: int | None = None
    tags: list[str] = []
    state: MonitorState = MonitorState()


class IssueAttributes(DatadogPayload):
    error_message: str | None = None
    error_type: str | None = None
    file_path: str | None = None
    function_name: str | None = None
    first_seen: int | None = None
    last_seen: int | None = None
    first_seen_version: str | None = None
    last_seen_version: str | None = None
    service: str | None = None
    state: str | None = None


class IssueEntry(DatadogPayload):
    id: str
    type: str
    attributes: IssueAttributes = IssueAttributes()


class IssueResponse(DatadogPayload):
    data: IssueEntry


class IssueSearchCounts(DatadogPayload):
    total_count: int | None = None
    impacted_users: int | None = None


class IssueSearchResult(DatadogPayload):
    id: str
    attributes: IssueSearchCounts = IssueSearchCounts()


class IssuesSearchResponse(DatadogPayload):
    data: list[IssueSearchResult] = []
    included: list[IssueEntry] = []


class DatadogError(DatadogPayload):
    errors: list[str | dict[str, JsonValue]] = []


class DatadogRequest(BaseModel):
    model_config = ConfigDict(frozen=True, extra="forbid", validate_by_name=True, serialize_by_alias=True)


class LogsFilter(DatadogRequest):
    query: str
    start: Annotated[str, Field(alias="from")]
    end: Annotated[str, Field(alias="to")]


class LogsPage(DatadogRequest):
    limit: int


class LogsListRequest(DatadogRequest):
    filter: LogsFilter
    sort: str = "-timestamp"
    page: LogsPage


class LogsCompute(DatadogRequest):
    aggregation: str = "count"
    type: str = "total"


class LogsGroupSort(DatadogRequest):
    aggregation: str = "count"
    order: str = "desc"
    type: str = "measure"


class LogsGroupBy(DatadogRequest):
    facet: str
    limit: int
    sort: LogsGroupSort = LogsGroupSort()


class LogsAggregateRequest(DatadogRequest):
    filter: LogsFilter
    compute: list[LogsCompute] = [LogsCompute()]
    group_by: list[LogsGroupBy]


class SpansRequestAttributes(DatadogRequest):
    filter: LogsFilter
    sort: str = "-timestamp"
    page: LogsPage


class SpansRequestData(DatadogRequest):
    type: str = "search_request"
    attributes: SpansRequestAttributes


class SpansListRequest(DatadogRequest):
    data: SpansRequestData


class IssuesRequestAttributes(DatadogRequest):
    query: str
    start: Annotated[int, Field(alias="from")]
    end: Annotated[int, Field(alias="to")]
    persona: str = "ALL"
    order_by: str = "TOTAL_COUNT"


class IssuesRequestData(DatadogRequest):
    type: str = "search_request"
    attributes: IssuesRequestAttributes


class IssuesSearchRequest(DatadogRequest):
    data: IssuesRequestData
