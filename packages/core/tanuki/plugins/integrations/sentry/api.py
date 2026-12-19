from datetime import datetime
from typing import Annotated
from uuid import UUID

from pydantic import AnyHttpUrl, AwareDatetime, ConfigDict, Field, JsonValue

from tanuki.plugins.integrations.sentry.schema import SentryEventId, SentryIssueId, SentrySlug
from tanuki.schema.base import Schema


class SentryApiSchema(Schema):
    model_config = ConfigDict(frozen=True, extra="ignore", populate_by_name=True)


class SentryApiError(SentryApiSchema):
    detail: JsonValue = None


class SentryApiProject(SentryApiSchema):
    id: str
    slug: str
    name: str
    platform: str | None = None


class SentryApiProjectRef(SentryApiSchema):
    id: str
    slug: str


class SentryApiActor(SentryApiSchema):
    type: str | None = None
    id: str | None = None
    name: str | None = None
    email: str | None = None


class SentryApiIssue(SentryApiSchema):
    id: str
    short_id: Annotated[str | None, Field(alias="shortId")] = None
    title: str
    culprit: str | None = None
    permalink: str
    status: str
    substatus: str | None = None
    level: str | None = None
    count: int = 0
    user_count: Annotated[int, Field(alias="userCount")] = 0
    first_seen: Annotated[datetime | None, Field(alias="firstSeen")] = None
    last_seen: Annotated[datetime | None, Field(alias="lastSeen")] = None
    project: SentryApiProjectRef
    assigned_to: Annotated[SentryApiActor | None, Field(alias="assignedTo")] = None


class SentryApiTag(SentryApiSchema):
    key: str
    value: str | None = None


class SentryApiRelease(SentryApiSchema):
    version: str


class SentryApiEntry(SentryApiSchema):
    type: str
    data: JsonValue = None


class SentryApiEvent(SentryApiSchema):
    id: str
    event_id: Annotated[str, Field(alias="eventID")]
    group_id: Annotated[str | None, Field(alias="groupID")] = None
    title: str = ""
    message: str | None = None
    platform: str | None = None
    date_created: Annotated[datetime | None, Field(alias="dateCreated")] = None
    tags: list[SentryApiTag] = Field(default_factory=list)
    release: SentryApiRelease | None = None
    entries: list[SentryApiEntry] = Field(default_factory=list)


class SentryApiEventListItem(SentryApiSchema):
    id: str
    event_id: Annotated[str, Field(alias="eventID")]
    message: str | None = None
    title: str = ""
    date_created: Annotated[datetime | None, Field(alias="dateCreated")] = None
    tags: list[SentryApiTag] = Field(default_factory=list)


class SentryApiFrame(SentryApiSchema):
    filename: str | None = None
    abs_path: Annotated[str | None, Field(alias="absPath")] = None
    module: str | None = None
    function: str | None = None
    line: Annotated[int | None, Field(alias="lineNo")] = None
    in_app: Annotated[bool | None, Field(alias="inApp")] = None
    context: list[tuple[int, str | None]] = Field(default_factory=list)


class SentryApiStacktrace(SentryApiSchema):
    frames: list[SentryApiFrame] = Field(default_factory=list)


class SentryApiMechanism(SentryApiSchema):
    handled: bool | None = None


class SentryApiExceptionValue(SentryApiSchema):
    type: str | None = None
    value: str | None = None
    mechanism: SentryApiMechanism | None = None
    stacktrace: SentryApiStacktrace | None = None


class SentryApiExceptionEntry(SentryApiSchema):
    values: list[SentryApiExceptionValue] = Field(default_factory=list)


class SentryApiBreadcrumb(SentryApiSchema):
    timestamp: datetime | None = None
    category: str | None = None
    level: str | None = None
    message: str | None = None
    data: JsonValue = None


class SentryApiThread(SentryApiSchema):
    name: str | None = None
    crashed: bool | None = None
    current: bool | None = None
    stacktrace: SentryApiStacktrace | None = None


class SentryApiThreadsEntry(SentryApiSchema):
    values: list[SentryApiThread] = Field(default_factory=list)


class SentryApiBreadcrumbsEntry(SentryApiSchema):
    values: list[SentryApiBreadcrumb] = Field(default_factory=list)


class SentryApiRequestEntry(SentryApiSchema):
    method: str | None = None
    url: str | None = None


class SentryApiMessageEntry(SentryApiSchema):
    formatted: str | None = None
    message: str | None = None


class SentryApiIssueUpdate(SentryApiSchema):
    status: str | None = None
    substatus: str | None = None
    assigned_to: Annotated[str | None, Field(serialization_alias="assignedTo")] = None


class SentryApiNoteCreate(SentryApiSchema):
    text: str


class SentryApiNote(SentryApiSchema):
    id: str


class SentryInstallation(SentryApiSchema):
    uuid: UUID


class SentryEnvelope(SentryApiSchema):
    action: str
    installation: SentryInstallation


class SentryWebhookProject(SentryApiSchema):
    slug: SentrySlug


class SentryWebhookIssue(SentryApiSchema):
    id: SentryIssueId
    project: SentryWebhookProject
    status: str
    substatus: str | None = None
    last_seen: AwareDatetime = Field(alias="lastSeen")
    environment: str | None = None


class SentryWebhookEvent(SentryApiSchema):
    issue_id: SentryIssueId
    event_id: SentryEventId
    url: AnyHttpUrl
    environment: str | None = None
    tags: list[tuple[str, str]] = Field(default_factory=list)


class SentryWebhookData(SentryApiSchema):
    issue: SentryWebhookIssue | None = None
    event: SentryWebhookEvent | None = None
    triggered_rule: str | None = None


class SentryDelivery(SentryEnvelope):
    data: SentryWebhookData
