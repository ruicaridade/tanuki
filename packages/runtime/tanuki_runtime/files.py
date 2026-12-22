import asyncio
import logging
from abc import ABC, abstractmethod
from collections.abc import AsyncGenerator
from contextlib import asynccontextmanager
from http import HTTPStatus
from pathlib import Path
from typing import override
from uuid import uuid4

import anyio
import httpx2

from tanuki_protocol.runtime import FileOutcome, FileRequest
from tanuki_runtime.app import Channel

logger = logging.getLogger(__name__)

RETRY_SECONDS = 2


class FileError(Exception):
    pass


class WorkspaceFiles(ABC):
    @abstractmethod
    async def read(self, path: str, limit: int) -> bytes: ...

    @abstractmethod
    async def write(self, path: str, data: bytes) -> None: ...

    @abstractmethod
    async def exists(self, path: str) -> bool: ...


class LocalFiles(WorkspaceFiles):
    def __init__(self, root: Path) -> None:
        self.root = anyio.Path(root)

    @override
    async def read(self, path: str, limit: int) -> bytes:
        target = await self._contained(path=path)

        if not await target.is_file():
            raise FileError("it isn't a file")

        if (await target.stat()).st_size > limit:
            raise FileError(f"it's larger than {limit} bytes")

        return await target.read_bytes()

    @override
    async def write(self, path: str, data: bytes) -> None:
        target = await self._contained(path=path)

        if await target.exists() and not await target.is_file():
            raise FileError("it isn't a file")

        await target.parent.mkdir(parents=True, exist_ok=True)
        partial = target.with_name(f".{uuid4().hex}.partial")

        try:
            await partial.write_bytes(data)
            await partial.replace(target)
        finally:
            await partial.unlink(missing_ok=True)

    @override
    async def exists(self, path: str) -> bool:
        return await (await self._contained(path=path)).exists()

    async def _contained(self, path: str) -> anyio.Path:
        root = await self.root.resolve()
        target = await (root / path).resolve()

        if target == root or not target.is_relative_to(root):
            raise FileError("it must be a path inside the workspace")

        return target


@asynccontextmanager
async def share(channel: Channel, files: WorkspaceFiles | None) -> AsyncGenerator[str]:
    if files is None:
        yield channel.assignment.instructions
        return

    server = asyncio.create_task(_serve(channel=channel, files=files))

    try:
        receipt = await channel.send(kind="ready")
        yield "\n\n".join(
            text for text in (channel.assignment.instructions, receipt.instructions) if text is not None
        )
    finally:
        server.cancel()
        await asyncio.wait({server})


async def _serve(channel: Channel, files: WorkspaceFiles) -> None:
    outcome: FileOutcome | None = None

    while True:
        try:
            request = await _next(channel=channel, outcome=outcome)
            outcome = None

            if request is not None:
                outcome = await _answer(channel=channel, files=files, request=request)
        except httpx2.HTTPError as error:
            logger.warning("Workspace file request failed (%s)", type(error).__name__)
            await asyncio.sleep(RETRY_SECONDS)


async def _next(channel: Channel, outcome: FileOutcome | None) -> FileRequest | None:
    response = await channel.client.post(
        f"{channel.assignment.execution}/files",
        headers=channel.headers,
        json=None if outcome is None else outcome.model_dump(mode="json"),
    )

    if response.status_code == HTTPStatus.NO_CONTENT:
        return None

    return FileRequest.model_validate_json(response.raise_for_status().content)


async def _answer(channel: Channel, files: WorkspaceFiles, request: FileRequest) -> FileOutcome:
    url = f"{channel.assignment.execution}/files/{request.identifier}"

    try:
        if request.operation == "read":
            content = await files.read(path=request.path, limit=request.limit)
            response = await channel.client.put(url, headers=channel.headers, content=content)
            response.raise_for_status()
        elif request.replace or not await files.exists(path=request.path):
            response = await channel.client.get(url, headers=channel.headers)
            await files.write(path=request.path, data=response.raise_for_status().content)
    except (FileError, OSError, ValueError) as error:
        return FileOutcome(identifier=request.identifier, error=_reason(error=error))
    except httpx2.HTTPStatusError as error:
        reason = f"the transfer was refused with status {error.response.status_code}"
        return FileOutcome(identifier=request.identifier, error=reason)

    return FileOutcome(identifier=request.identifier)


def _reason(error: FileError | OSError | ValueError) -> str:
    match error:
        case FileError():
            return str(error)
        case FileNotFoundError():
            return "it doesn't exist"
        case OSError(strerror=str(reason)):
            return reason
        case _:
            return "it couldn't be read or written"
