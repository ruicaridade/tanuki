from collections.abc import Sequence

import httpx2
from pydantic import BaseModel, JsonValue, TypeAdapter, ValidationError

from tanuki.plugins.integrations.sentry.api import (
    SentryApiError,
    SentryApiEvent,
    SentryApiEventListItem,
    SentryApiIssue,
    SentryApiIssueUpdate,
    SentryApiNote,
    SentryApiNoteCreate,
    SentryApiProject,
)
from tanuki.plugins.integrations.sentry.errors import SentryRequestError
from tanuki.plugins.integrations.sentry.schema import SentryEventChoice, SentryIssueSort

PROJECTS = TypeAdapter(list[SentryApiProject])
ISSUES = TypeAdapter(list[SentryApiIssue])
EVENTS = TypeAdapter(list[SentryApiEventListItem])
ISSUE = TypeAdapter(SentryApiIssue)
EVENT = TypeAdapter(SentryApiEvent)
NOTE = TypeAdapter(SentryApiNote)
JSON: TypeAdapter[JsonValue] = TypeAdapter(JsonValue)
PROJECT_PAGE_LIMIT = 10
JSON_HEADERS = {"Content-Type": "application/json"}
DETAIL_LIMIT = 500


class SentryClient:
    def __init__(self, http: httpx2.AsyncClient, organization: str) -> None:
        self.http = http
        self.organization = organization

    async def list_projects(self) -> list[SentryApiProject]:
        found: list[SentryApiProject] = []
        cursor: str | None = None

        for _ in range(PROJECT_PAGE_LIMIT):
            params = () if cursor is None else (("cursor", cursor),)
            response = await self._send(
                method="GET", path=f"organizations/{self.organization}/projects/", params=params
            )
            found.extend(_parse(adapter=PROJECTS, response=response))
            cursor = _next_cursor(response=response)

            if cursor is None:
                break

        return found

    async def list_issues(
        self,
        *,
        query: str,
        project_ids: Sequence[str],
        environment: str | None,
        period: str,
        sort: SentryIssueSort,
        limit: int,
    ) -> list[SentryApiIssue]:
        params = [
            ("query", query),
            ("statsPeriod", period),
            ("sort", sort.value),
            ("limit", str(limit)),
            *(("project", project_id) for project_id in project_ids),
        ]

        if environment is not None:
            params.append(("environment", environment))

        response = await self._send(
            method="GET", path=f"organizations/{self.organization}/issues/", params=tuple(params)
        )
        return _parse(adapter=ISSUES, response=response)

    async def get_issue(self, issue: str) -> SentryApiIssue:
        response = await self._send(method="GET", path=self._issue_path(issue=issue))
        return _parse(adapter=ISSUE, response=response)

    async def get_issue_event(self, issue_id: str, choice: SentryEventChoice) -> SentryApiEvent:
        response = await self._send(
            method="GET",
            path=f"{self._issue_path(issue=issue_id)}events/{choice.value}/",
            params=(("collapse", "adjacentEvents"),),
        )
        return _parse(adapter=EVENT, response=response)

    async def list_issue_events(self, issue_id: str, period: str, limit: int) -> list[SentryApiEventListItem]:
        response = await self._send(
            method="GET",
            path=f"{self._issue_path(issue=issue_id)}events/",
            params=(("statsPeriod", period), ("per_page", str(limit))),
        )
        return _parse(adapter=EVENTS, response=response)[:limit]

    async def get_event(self, project: str, event_id: str) -> SentryApiEvent:
        response = await self._send(
            method="GET", path=f"projects/{self.organization}/{project}/events/{event_id}/"
        )
        return _parse(adapter=EVENT, response=response)

    async def update_issue(self, issue_id: str, update: SentryApiIssueUpdate) -> None:
        await self._send(
            method="PUT",
            path=self._issue_path(issue=issue_id),
            body=update,
        )

    async def create_note(self, issue_id: str, text: str) -> SentryApiNote:
        response = await self._send(
            method="POST",
            path=f"{self._issue_path(issue=issue_id)}notes/",
            body=SentryApiNoteCreate(text=text),
        )
        return _parse(adapter=NOTE, response=response)

    def _issue_path(self, issue: str) -> str:
        return f"organizations/{self.organization}/issues/{issue}/"

    async def _send(
        self,
        *,
        method: str,
        path: str,
        params: tuple[tuple[str, str], ...] = (),
        body: BaseModel | None = None,
    ) -> httpx2.Response:
        content = None if body is None else body.model_dump_json(by_alias=True, exclude_none=True)

        try:
            response = await self.http.request(
                method=method,
                url=path,
                params=params,
                content=content,
                headers=None if content is None else JSON_HEADERS,
            )
        except httpx2.HTTPError as error:
            raise SentryRequestError(
                status_code=None, detail=f"couldn't reach Sentry ({type(error).__name__})"
            ) from error

        if not response.is_success:
            raise SentryRequestError(status_code=response.status_code, detail=_detail(response=response))

        return response


def _parse[Parsed](adapter: TypeAdapter[Parsed], response: httpx2.Response) -> Parsed:
    try:
        return adapter.validate_json(response.content)
    except ValidationError as error:
        raise SentryRequestError(
            status_code=response.status_code, detail=f"Sentry sent an unexpected response: {error}"
        ) from error


def _detail(response: httpx2.Response) -> str:
    try:
        parsed = SentryApiError.model_validate_json(response.content)
    except ValidationError:
        return response.reason_phrase or "request failed"

    if parsed.detail is None:
        return response.reason_phrase or "request failed"

    detail = parsed.detail if isinstance(parsed.detail, str) else JSON.dump_json(parsed.detail).decode()
    return detail[:DETAIL_LIMIT]


def _next_cursor(response: httpx2.Response) -> str | None:
    following = response.links.get("next")

    if following is None or following.get("results") != "true":
        return None

    return following.get("cursor")
