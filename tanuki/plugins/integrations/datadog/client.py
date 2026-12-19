from datetime import datetime

import httpx2
from pydantic import BaseModel, ValidationError

from tanuki.plugins.integrations.datadog.errors import DatadogRequestError
from tanuki.plugins.integrations.datadog.schema import (
    DatadogError,
    IssueResponse,
    IssuesRequestAttributes,
    IssuesRequestData,
    IssuesSearchRequest,
    IssuesSearchResponse,
    LogsAggregateRequest,
    LogsAggregateResponse,
    LogsFilter,
    LogsGroupBy,
    LogsListRequest,
    LogsListResponse,
    LogsPage,
    MetricsQueryResponse,
    Monitor,
    MonitorSearchResponse,
    SpansListRequest,
    SpansListResponse,
    SpansRequestAttributes,
    SpansRequestData,
    TraceResponse,
)

MILLISECONDS = 1000
TRACE_FIELDS = (
    "error.message",
    "error.type",
    "error.stack",
    "http.method",
    "http.url",
    "http.route",
    "http.status_code",
    "db.statement",
    "peer.service",
    "version",
)
REFUSED = {
    httpx2.codes.UNAUTHORIZED: "the connection's API or application key was refused",
    httpx2.codes.FORBIDDEN: "the connection's application key lacks the read permission this needs",
    httpx2.codes.NOT_FOUND: "nothing was found",
    httpx2.codes.TOO_MANY_REQUESTS: "the rate limit was hit; wait a minute before trying again",
}
DETAIL_LIMIT = 300


class DatadogApi:
    def __init__(self, client: httpx2.AsyncClient) -> None:
        self.client = client

    async def search_logs(self, query: str, start: datetime, end: datetime, limit: int) -> LogsListResponse:
        return await self._send(
            action="search logs",
            method="POST",
            path="/api/v2/logs/events/search",
            response=LogsListResponse,
            body=LogsListRequest(
                filter=_filter(query=query, start=start, end=end), page=LogsPage(limit=limit)
            ),
        )

    async def aggregate_logs(
        self, query: str, start: datetime, end: datetime, facet: str, limit: int
    ) -> LogsAggregateResponse:
        return await self._send(
            action="count logs",
            method="POST",
            path="/api/v2/logs/analytics/aggregate",
            response=LogsAggregateResponse,
            body=LogsAggregateRequest(
                filter=_filter(query=query, start=start, end=end),
                group_by=[LogsGroupBy(facet=facet, limit=limit)],
            ),
        )

    async def search_spans(self, query: str, start: datetime, end: datetime, limit: int) -> SpansListResponse:
        return await self._send(
            action="search spans",
            method="POST",
            path="/api/v2/spans/events/search",
            response=SpansListResponse,
            body=SpansListRequest(
                data=SpansRequestData(
                    attributes=SpansRequestAttributes(
                        filter=_filter(query=query, start=start, end=end), page=LogsPage(limit=limit)
                    )
                )
            ),
        )

    async def get_trace(self, trace_id: str) -> TraceResponse:
        return await self._send(
            action=f"read trace {trace_id}",
            method="GET",
            path=f"/api/v2/trace/{trace_id}",
            response=TraceResponse,
            params={"include_fields": ",".join(TRACE_FIELDS)},
        )

    async def query_metrics(self, query: str, start: datetime, end: datetime) -> MetricsQueryResponse:
        return await self._send(
            action="query metrics",
            method="GET",
            path="/api/v1/query",
            response=MetricsQueryResponse,
            params={"query": query, "from": str(int(start.timestamp())), "to": str(int(end.timestamp()))},
        )

    async def search_monitors(self, query: str, limit: int) -> MonitorSearchResponse:
        return await self._send(
            action="search monitors",
            method="GET",
            path="/api/v1/monitor/search",
            response=MonitorSearchResponse,
            params={"query": query, "page": "0", "per_page": str(limit)},
        )

    async def get_monitor(self, monitor_id: int) -> Monitor:
        return await self._send(
            action=f"read monitor {monitor_id}",
            method="GET",
            path=f"/api/v1/monitor/{monitor_id}",
            response=Monitor,
            params={"group_states": "all"},
        )

    async def search_issues(self, query: str, start: datetime, end: datetime) -> IssuesSearchResponse:
        return await self._send(
            action="search Error Tracking issues",
            method="POST",
            path="/api/v2/error-tracking/issues/search",
            response=IssuesSearchResponse,
            params={"include": "issue"},
            body=IssuesSearchRequest(
                data=IssuesRequestData(
                    attributes=IssuesRequestAttributes(
                        query=query,
                        start=int(start.timestamp() * MILLISECONDS),
                        end=int(end.timestamp() * MILLISECONDS),
                    )
                )
            ),
        )

    async def get_issue(self, issue_id: str) -> IssueResponse:
        return await self._send(
            action=f"read Error Tracking issue {issue_id}",
            method="GET",
            path=f"/api/v2/error-tracking/issues/{issue_id}",
            response=IssueResponse,
        )

    async def _send[Response: BaseModel](
        self,
        *,
        action: str,
        method: str,
        path: str,
        response: type[Response],
        params: dict[str, str] | None = None,
        body: BaseModel | None = None,
    ) -> Response:
        try:
            answer = await self.client.request(
                method=method,
                url=path,
                params=params,
                content=None if body is None else body.model_dump_json(exclude_none=True),
                headers=None if body is None else {"content-type": "application/json"},
            )
        except httpx2.HTTPError as error:
            raise DatadogRequestError(action=action, reason=type(error).__name__) from error

        if answer.is_error:
            raise DatadogRequestError(action=action, reason=_refusal(answer=answer))

        try:
            return response.model_validate_json(answer.content)
        except ValidationError as error:
            raise DatadogRequestError(action=action, reason="the response had an unexpected shape") from error


def _filter(query: str, start: datetime, end: datetime) -> LogsFilter:
    return LogsFilter(query=query, start=start.isoformat(), end=end.isoformat())


def _refusal(answer: httpx2.Response) -> str:
    reason = REFUSED.get(answer.status_code, f"it answered HTTP {answer.status_code}")

    try:
        detail = DatadogError.model_validate_json(answer.content)
    except ValidationError:
        return reason

    messages = [message for message in detail.errors if isinstance(message, str)]
    return f"{reason} ({'; '.join(messages)[:DETAIL_LIMIT]})" if messages else reason
