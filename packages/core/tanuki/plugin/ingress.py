from abc import ABC, abstractmethod
from dataclasses import dataclass
from typing import TYPE_CHECKING

from fastapi import Request, Response
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.plugin import PayloadTooLargeError
from tanuki.plugin.base import Plugin
from tanuki.schema.events.base import Event

if TYPE_CHECKING:
    pass


@dataclass(frozen=True)
class Ingress:
    response: Response
    events: list[Event]


async def read_body(request: Request, limit: int) -> bytes:
    declared = request.headers.get("content-length")

    if declared is not None and declared.isdigit() and int(declared) > limit:
        raise PayloadTooLargeError(limit=limit)

    body = bytearray()

    async for chunk in request.stream():
        body.extend(chunk)

        if len(body) > limit:
            raise PayloadTooLargeError(limit=limit)

    return bytes(body)


class EventSource(Plugin, ABC):
    @abstractmethod
    async def receive(self, request: Request, db: AsyncSession) -> Ingress: ...
