import asyncio
from datetime import timedelta
from typing import Annotated

import httpx2
from pydantic import AwareDatetime, Field, StringConstraints, TypeAdapter

from tanuki.lib.clock import utc_now
from tanuki.plugins.integrations.google_drive.api import GoogleApiSchema
from tanuki.plugins.integrations.google_drive.client import GoogleDriveClient, _parse
from tanuki.plugins.integrations.google_drive.errors import GoogleDriveRequestError
from tanuki.plugins.integrations.google_drive.events import DRIVE_CHANGES

WORKSPACE = "https://workspaceevents.googleapis.com/v1"
SUBSCRIPTIONS = f"{WORKSPACE}/subscriptions"
FILE_PREFIX = "//drive.googleapis.com/files/"
RENEW_BEFORE = timedelta(days=1)
LIFETIME = "604800s"
OPERATION_CHECKS = 6
EVENT_FILTER = " OR ".join(f'event_types:"{name}"' for name in DRIVE_CHANGES)


class NotificationEndpoint(GoogleApiSchema):
    topic: Annotated[str, Field(alias="pubsubTopic")]


class DriveOptions(GoogleApiSchema):
    descendants: Annotated[bool, Field(alias="includeDescendants")] = False


class WorkspaceSubscriptionCreate(GoogleApiSchema):
    target: Annotated[str, Field(alias="targetResource")]
    types: Annotated[list[str], Field(alias="eventTypes")]
    endpoint: Annotated[NotificationEndpoint, Field(alias="notificationEndpoint")]
    options: Annotated[DriveOptions, Field(alias="driveOptions")]
    ttl: str = LIFETIME


class WorkspaceSubscriptionPatch(GoogleApiSchema):
    types: Annotated[list[str] | None, Field(alias="eventTypes")] = None
    ttl: str | None = None


class WorkspaceSubscription(GoogleApiSchema):
    name: Annotated[str, StringConstraints(pattern=r"^subscriptions/[A-Za-z0-9_-]+$")]
    target: Annotated[str, Field(alias="targetResource")]
    types: Annotated[list[str], Field(alias="eventTypes")]
    endpoint: Annotated[NotificationEndpoint, Field(alias="notificationEndpoint")]
    options: Annotated[DriveOptions, Field(alias="driveOptions", default_factory=DriveOptions)]
    expires: Annotated[AwareDatetime, Field(alias="expireTime")]
    state: str


class WorkspaceSubscriptionPage(GoogleApiSchema):
    subscriptions: Annotated[list[WorkspaceSubscription], Field(default_factory=list)]
    next_page: Annotated[str | None, Field(alias="nextPageToken")] = None


class OperationError(GoogleApiSchema):
    code: int
    message: str


class WorkspaceOperation(GoogleApiSchema):
    name: Annotated[str, StringConstraints(pattern=r"^[A-Za-z0-9_/-]+$")]
    done: bool = False
    error: OperationError | None = None


PAGE = TypeAdapter(WorkspaceSubscriptionPage)
OPERATION = TypeAdapter(WorkspaceOperation)


class GoogleWorkspaceClient(GoogleDriveClient):
    async def list_watches(self, topic: str) -> dict[str, WorkspaceSubscription]:
        params = [("filter", EVENT_FILTER)]
        watches: dict[str, WorkspaceSubscription] = {}

        while True:
            response = await self._send(method="GET", path=SUBSCRIPTIONS, params=tuple(params))
            page = _parse(adapter=PAGE, response=response)

            for watch in page.subscriptions:
                if watch.endpoint.topic == topic and watch.target.startswith(FILE_PREFIX):
                    watches[watch.target] = watch

            if page.next_page is None:
                return watches

            params = [("filter", EVENT_FILTER), ("pageToken", page.next_page)]

    async def create_watch(self, topic: str, target: str, types: list[str], folder: bool) -> None:
        draft = WorkspaceSubscriptionCreate(
            target=target,
            types=types,
            endpoint=NotificationEndpoint(topic=topic),
            options=DriveOptions(descendants=folder),
        )
        await self._complete(response=await self._send(method="POST", path=SUBSCRIPTIONS, body=draft))

    async def update_watch(self, watch: WorkspaceSubscription, types: list[str]) -> None:
        path = f"{WORKSPACE}/{watch.name}"

        if watch.state == "SUSPENDED":
            await self._complete(response=await self._send(method="POST", path=f"{path}:reactivate"))

        changes: list[tuple[str, WorkspaceSubscriptionPatch]] = []

        if sorted(watch.types) != types:
            changes.append(("eventTypes", WorkspaceSubscriptionPatch(types=types)))

        if watch.expires < utc_now() + RENEW_BEFORE:
            changes.append(("ttl", WorkspaceSubscriptionPatch(ttl=LIFETIME)))

        for field, patch in changes:
            response = await self._send(
                method="PATCH", path=path, params=(("updateMask", field),), body=patch
            )
            await self._complete(response=response)

    async def delete_watch(self, watch: WorkspaceSubscription) -> None:
        response = await self._send(
            method="DELETE", path=f"{WORKSPACE}/{watch.name}", params=(("allowMissing", "true"),)
        )
        await self._complete(response=response)

    async def _complete(self, response: httpx2.Response) -> None:
        operation = _parse(adapter=OPERATION, response=response)

        for attempt in range(OPERATION_CHECKS):
            if operation.done:
                break

            await asyncio.sleep(delay=0.25 * 2**attempt)
            result = await self._send(method="GET", path=f"{WORKSPACE}/{operation.name}")
            operation = _parse(adapter=OPERATION, response=result)

        if operation.error is not None:
            raise GoogleDriveRequestError(status_code=None, detail=operation.error.message)

        if not operation.done:
            raise GoogleDriveRequestError(status_code=None, detail="Drive watch operation still pending")
