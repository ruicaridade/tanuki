from datetime import datetime
from typing import Annotated

from pydantic import ConfigDict, Field, SecretStr

from tanuki.schema.base import Schema


class GoogleApiSchema(Schema):
    model_config = ConfigDict(frozen=True, extra="ignore", populate_by_name=True)


class GoogleApiToken(GoogleApiSchema):
    access_token: SecretStr
    expires_in: int


class GoogleApiTokenError(GoogleApiSchema):
    error: str | None = None
    error_description: str | None = None


class GoogleApiErrorDetail(GoogleApiSchema):
    message: str | None = None


class GoogleApiError(GoogleApiSchema):
    error: GoogleApiErrorDetail | None = None


class GoogleApiShortcut(GoogleApiSchema):
    target_id: Annotated[str, Field(alias="targetId")]


class GoogleApiFile(GoogleApiSchema):
    id: str
    name: str
    mime_type: Annotated[str, Field(alias="mimeType")]
    modified_time: Annotated[datetime | None, Field(alias="modifiedTime")] = None
    web_view_link: Annotated[str | None, Field(alias="webViewLink")] = None
    drive_id: Annotated[str | None, Field(alias="driveId")] = None
    parents: Annotated[list[str], Field(default_factory=list)]
    size: int | None = None
    shortcut_details: Annotated[GoogleApiShortcut | None, Field(alias="shortcutDetails")] = None


class GoogleApiFileList(GoogleApiSchema):
    files: Annotated[list[GoogleApiFile], Field(default_factory=list)]


class GoogleApiDrive(GoogleApiSchema):
    id: str
    name: str


class GoogleApiDriveList(GoogleApiSchema):
    drives: Annotated[list[GoogleApiDrive], Field(default_factory=list)]
    next_page_token: Annotated[str | None, Field(alias="nextPageToken")] = None


class GoogleApiFileCreate(GoogleApiSchema):
    name: str
    mime_type: Annotated[str, Field(alias="mimeType")]
    parents: list[str]


class GoogleApiComment(GoogleApiSchema):
    id: str


class GoogleApiCommentCreate(GoogleApiSchema):
    content: str
