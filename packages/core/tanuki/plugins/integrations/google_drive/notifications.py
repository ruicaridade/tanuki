import asyncio
import base64
import binascii
import hashlib
from time import monotonic
from typing import Annotated, Literal
from uuid import UUID

import httpx2
import jwt
from pydantic import AliasChoices, AwareDatetime, Field, StringConstraints, ValidationError

from tanuki.errors.identity import UnauthenticatedError
from tanuki.plugins.integrations.google_drive.api import GoogleApiSchema
from tanuki.plugins.integrations.google_drive.errors import (
    GoogleDriveNotificationError,
    GoogleDriveWatchError,
)
from tanuki.plugins.integrations.google_drive.events import (
    DRIVE_CHANGES,
    GoogleDriveNotificationReceived,
    GoogleDriveSyncRequested,
)
from tanuki.plugins.integrations.google_drive.schema import GoogleDriveId, GoogleDriveNotifications
from tanuki.schema.events.base import Event

KEYS_URL = "https://www.googleapis.com/oauth2/v3/certs"
KEY_LIFETIME = 1800
REFRESH_INTERVAL = 60


class PushIdentity(GoogleApiSchema):
    email: str
    email_verified: Literal[True]


class GooglePushVerifier:
    def __init__(self, http: httpx2.AsyncClient) -> None:
        self.http = http
        self.keys: dict[str, jwt.PyJWK] = {}
        self.refreshed = 0.0
        self.lock = asyncio.Lock()

    async def verify(self, authorization: str | None, settings: GoogleDriveNotifications) -> None:
        scheme, _, token = (authorization or "").partition(" ")

        if scheme.lower() != "bearer" or not token:
            raise UnauthenticatedError

        try:
            identifier = jwt.get_unverified_header(jwt=token).get("kid")
            if not isinstance(identifier, str):
                raise UnauthenticatedError

            key = await self._key(identifier=identifier)
            identity = PushIdentity.model_validate(
                jwt.decode(
                    jwt=token,
                    key=key,
                    algorithms=["RS256"],
                    audience=settings.audience,
                    issuer=["https://accounts.google.com", "accounts.google.com"],
                    options={"require": ["exp", "iat", "sub", "aud", "iss"]},
                )
            )
        except (jwt.PyJWTError, ValidationError) as error:
            raise UnauthenticatedError from error

        if identity.email != settings.service_account:
            raise UnauthenticatedError

    async def _key(self, identifier: str) -> jwt.PyJWK:
        async with self.lock:
            age = monotonic() - self.refreshed
            if (
                not self.keys
                or age >= KEY_LIFETIME
                or (identifier not in self.keys and age >= REFRESH_INTERVAL)
            ):
                try:
                    response = await self.http.get(url=KEYS_URL)
                    response.raise_for_status()
                    keys = jwt.PyJWKSet.from_json(data=response.text)
                except (httpx2.HTTPError, jwt.PyJWTError, ValueError) as error:
                    raise GoogleDriveWatchError("Google signing keys unavailable") from error

                self.keys = {key.key_id: key for key in keys.keys if key.key_id is not None}
                self.refreshed = monotonic()

            if identifier not in self.keys:
                raise UnauthenticatedError

            return self.keys[identifier]


class CloudAttributes(GoogleApiSchema):
    identifier: Annotated[str, Field(alias="ce-id", min_length=1)]
    source: Annotated[
        str,
        Field(alias="ce-source"),
        StringConstraints(pattern=r"^//workspaceevents\.googleapis\.com/subscriptions/[^/]+$"),
    ]
    change: Annotated[str, Field(alias="ce-type")]
    occurred_at: Annotated[AwareDatetime, Field(alias="ce-time")]


class PushMessage(GoogleApiSchema):
    attributes: CloudAttributes
    data: str = ""


class GooglePush(GoogleApiSchema):
    subscription: str
    message: PushMessage


class FileData(GoogleApiSchema):
    id: GoogleDriveId


class ResourceData(GoogleApiSchema):
    id: Annotated[str, Field(validation_alias=AliasChoices("id", "approvalId"))]
    file_id: Annotated[
        GoogleDriveId, Field(validation_alias=AliasChoices("file_id", "fileId", "targetFileId"))
    ]
    comment_id: Annotated[str | None, Field(validation_alias=AliasChoices("comment_id", "commentId"))] = None


class DriveData(GoogleApiSchema):
    file: FileData | None = None
    comment: ResourceData | None = None
    reply: ResourceData | None = None
    approval: ResourceData | None = None
    permission: Annotated[list[ResourceData], Field(default_factory=list)]

    def resources(self, change: str) -> list[ResourceData]:
        match change.split(".")[3]:
            case "file" if self.file:
                return [ResourceData(id=self.file.id, file_id=self.file.id)]
            case "comment" if self.comment:
                return [self.comment]
            case "reply" if self.reply:
                return [self.reply]
            case "approval" if self.approval:
                return [self.approval]
            case "permission" if self.permission:
                return self.permission
            case _:
                raise GoogleDriveNotificationError


def notifications(push: GooglePush, connection_id: UUID) -> list[Event]:
    attributes = push.message.attributes
    change = attributes.change
    identity = f"{connection_id}:{attributes.identifier}:{change}"

    if change.startswith("google.workspace.events.subscription."):
        return [
            GoogleDriveSyncRequested(
                connection_id=connection_id,
                key=f"google_drive.lifecycle:{hashlib.sha256(identity.encode()).hexdigest()}",
            )
        ]

    if change not in DRIVE_CHANGES:
        return []

    try:
        payload = DriveData.model_validate_json(base64.b64decode(push.message.data, validate=True))
    except (binascii.Error, ValidationError) as error:
        raise GoogleDriveNotificationError from error

    events: list[Event] = []
    for resource in payload.resources(change=change):
        digest = hashlib.sha256(f"{identity}:{resource.file_id}:{resource.id}".encode()).hexdigest()
        events.append(
            GoogleDriveNotificationReceived(
                key=f"google_drive.notification:{digest}",
                occurred_at=attributes.occurred_at,
                connection_id=connection_id,
                change=change,
                file_id=resource.file_id,
                resource_id=resource.id,
                comment_id=resource.id if payload.comment else resource.comment_id,
            )
        )

    return events
