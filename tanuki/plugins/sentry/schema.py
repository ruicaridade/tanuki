import re
from datetime import datetime
from enum import StrEnum
from typing import Annotated
from uuid import UUID

from pydantic import AfterValidator, AnyHttpUrl, Field, SecretStr, StringConstraints
from pydantic_settings import BaseSettings, SettingsConfigDict

from tanuki.schema.base import Schema

PLUGIN_NAME = "sentry"
HEADER_SAFE = re.compile(r"[\x21-\x7e]+")

SentrySlug = Annotated[str, StringConstraints(pattern=r"^[a-z0-9][a-z0-9_-]{0,99}$")]
SentryIssueId = Annotated[
    str,
    StringConstraints(pattern=r"^[A-Za-z0-9][A-Za-z0-9_-]{0,99}$"),
    Field(description="The issue's numeric id or short id, as 12345 or BACKEND-1A3"),
]
SentryEventId = Annotated[
    str,
    StringConstraints(pattern=r"^[0-9a-fA-F]{32}$"),
    Field(description="The event's 32-character hexadecimal id"),
]
SentryPeriod = Annotated[
    str,
    StringConstraints(pattern=r"^[1-9][0-9]{0,3}[mhdw]$"),
    Field(description="How far back to look, as 1h, 24h, 14d or 90d"),
]


def _header_safe(value: SecretStr) -> SecretStr:
    if HEADER_SAFE.fullmatch(value.get_secret_value()) is None:
        raise ValueError("must be printable ASCII with no spaces")

    return value


class SentryCredential(Schema):
    token: Annotated[
        SecretStr,
        AfterValidator(_header_safe),
        Field(
            description=(
                "An internal integration's token with Project, Issue & Event and Organization read access; "
                "add Issue & Event write access for connections that aren't read-only"
            )
        ),
    ]


class SentrySettings(Schema):
    organization: Annotated[SentrySlug, Field(description="The organization's slug")]
    base_url: Annotated[
        AnyHttpUrl,
        Field(
            description="Sentry's address: https://sentry.io, a regional URL such as https://de.sentry.io, "
            "or a self-hosted server"
        ),
    ] = AnyHttpUrl("https://sentry.io")
    read_only: Annotated[
        bool, Field(description="Offer only read tools, even when the token could change issues")
    ] = True


class SentryBotSettings(Schema):
    projects: Annotated[
        list[SentrySlug],
        Field(default_factory=list, description="Project slugs the bot may see; empty means every project"),
    ]


class SentryIssueSort(StrEnum):
    LAST_SEEN = "date"
    FIRST_SEEN = "new"
    EVENTS = "freq"
    USERS = "user"


class SentryEventChoice(StrEnum):
    RECOMMENDED = "recommended"
    LATEST = "latest"


class SentryIssueStatus(StrEnum):
    RESOLVED = "resolved"
    UNRESOLVED = "unresolved"
    IGNORED = "ignored"


class SentryIssueSearch(Schema):
    query: Annotated[
        str,
        StringConstraints(max_length=1000),
        Field(description="Sentry search syntax, as is:unresolved level:error TypeError"),
    ] = "is:unresolved"
    project: Annotated[SentrySlug | None, Field(description="Limit to one project slug")] = None
    environment: Annotated[
        str | None, StringConstraints(max_length=100), Field(description="Limit to one environment")
    ] = None
    period: SentryPeriod = "14d"
    sort: SentryIssueSort = SentryIssueSort.LAST_SEEN
    limit: Annotated[int, Field(ge=1, le=25)] = 10


class SentryIssueRead(Schema):
    issue: SentryIssueId
    event: Annotated[
        SentryEventChoice,
        Field(description="Which event to show: Sentry's recommended one, or the latest"),
    ] = SentryEventChoice.RECOMMENDED


class SentryIssueEvents(Schema):
    issue: SentryIssueId
    period: SentryPeriod = "14d"
    limit: Annotated[int, Field(ge=1, le=50)] = 10


class SentryEventRead(Schema):
    project: Annotated[SentrySlug, Field(description="The event's project slug")]
    event_id: SentryEventId


class SentryIssueStatusUpdate(Schema):
    issue: SentryIssueId
    status: SentryIssueStatus


class SentryIssueAssign(Schema):
    issue: SentryIssueId
    assignee: Annotated[
        str | None,
        StringConstraints(min_length=1, max_length=200),
        Field(description="A member's email or username, user:<id> or team:<id>; null to unassign"),
    ]


class SentryNoteCreate(Schema):
    issue: SentryIssueId
    text: Annotated[str, StringConstraints(min_length=1, max_length=5000)]


class SentryProjectListItem(Schema):
    slug: str
    name: str
    platform: str | None


class SentryIssueListItem(Schema):
    id: str
    short_id: str
    title: str
    culprit: str | None
    status: str
    substatus: str | None = None
    level: str | None
    project: str
    events: int
    users: int
    first_seen: datetime | None
    last_seen: datetime | None
    assigned_to: str | None
    url: str


class SentryFrame(Schema):
    location: str
    function: str | None
    line: int | None
    in_app: bool
    context: list[str]


class SentryException(Schema):
    type: str | None
    value: str | None
    handled: bool | None
    frames: list[SentryFrame]
    omitted_frames: int


class SentryThread(Schema):
    name: str | None
    frames: list[SentryFrame]
    omitted_frames: int


class SentryBreadcrumb(Schema):
    timestamp: datetime | None
    category: str | None
    level: str | None
    message: str | None
    data: str | None


class SentryRequest(Schema):
    method: str | None
    url: str | None


class SentryEventDetail(Schema):
    event_id: str
    issue_id: str | None
    project: str
    title: str
    message: str | None
    platform: str | None
    occurred_at: datetime | None
    release: str | None
    environment: str | None
    tags: dict[str, str]
    exceptions: list[SentryException]
    thread: SentryThread | None
    request: SentryRequest | None
    breadcrumbs: list[SentryBreadcrumb]
    omitted_breadcrumbs: int


class SentryIssueDetail(Schema):
    issue: SentryIssueListItem
    event: SentryEventDetail | None


class SentryEventListItem(Schema):
    event_id: str
    occurred_at: datetime | None
    message: str | None
    release: str | None
    environment: str | None


class SentryNoteDetail(Schema):
    id: str
    issue: SentryIssueListItem


class SentryWebhook(Schema):
    client_secret: Annotated[SecretStr, AfterValidator(_header_safe)]
    installation_id: UUID
    organization: SentrySlug
    regression_rule: Annotated[str, StringConstraints(min_length=1, max_length=200)] | None = None


class SentryWebhookSettings(BaseSettings):
    model_config = SettingsConfigDict(env_prefix="TANUKI_SENTRY_", extra="ignore")
    webhook: SentryWebhook | None = None
