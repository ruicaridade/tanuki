import asyncio
import logging
import signal
from abc import ABC, abstractmethod
from contextlib import suppress
from http import HTTPStatus
from pathlib import Path
from typing import Self
from urllib.parse import urlparse
from uuid import uuid4

import httpx2
from pydantic import Field, SecretStr, field_validator, model_validator
from pydantic_settings import BaseSettings, SettingsConfigDict

from tanuki_protocol.isolation import Placement
from tanuki_protocol.runtime import (
    DEFAULT_RUNTIME_NAMES,
    Assignment,
    HarnessKind,
    Receipt,
    Registration,
    RuntimeEvent,
    RuntimeEventKind,
    RuntimeName,
)
from tanuki_protocol.turns import HarnessResult, TurnUsage

logger = logging.getLogger(__name__)


class WorkerSettings(BaseSettings):
    model_config = SettingsConfigDict(env_prefix="TANUKI_WORKER_", frozen=True)
    placement: Placement = Placement()
    workspace_dir: Path = Path("workspaces")
    runtime_arn: str | None = Field(default=None, min_length=1, pattern=r"^\S+$")
    url: str
    token: SecretStr = Field(min_length=32)
    harness: HarnessKind = "pydantic-ai"
    name: RuntimeName | None = None
    models: frozenset[str] = Field(min_length=1)

    @model_validator(mode="after")
    def validate_placement(self) -> Self:
        if self.harness != "pydantic-ai" and self.placement != Placement():
            raise ValueError("Claude and Codex require a local environment and workspace")
        if (self.placement.environment == "agentcore") != (self.runtime_arn is not None):
            raise ValueError("AgentCore requires a runtime ARN and local workers must omit it")
        return self

    @field_validator("url")
    @classmethod
    def validate_url(cls, value: str) -> str:
        parsed = urlparse(value)
        if (
            parsed.hostname is None
            or parsed.username is not None
            or parsed.query
            or parsed.fragment
            or not (
                parsed.scheme == "https"
                or (parsed.scheme == "http" and parsed.hostname in {"localhost", "127.0.0.1", "::1"})
            )
        ):
            raise ValueError("Worker connections need HTTPS or loopback")
        return value.rstrip("/")


class Channel:
    def __init__(self, *, client: httpx2.AsyncClient, assignment: Assignment) -> None:
        self.client = client
        self.assignment = assignment
        self.sequence = 0
        self.lock = asyncio.Lock()

    @property
    def headers(self) -> dict[str, str]:
        return {"Authorization": f"Bearer {self.assignment.lease}"}

    @property
    def mcp_url(self) -> str:
        return str(self.client.base_url.join(f"{self.assignment.execution}/mcp"))

    async def send(
        self,
        kind: RuntimeEventKind,
        usage: TurnUsage | None = None,
        result: HarnessResult | None = None,
    ) -> Receipt:
        async with self.lock:
            event = RuntimeEvent(kind=kind, usage=usage, result=result, sequence=self.sequence + 1)
            for delay in (0, 0.25, 1, 2):
                await asyncio.sleep(delay)
                try:
                    response = await self.client.post(
                        f"{self.assignment.execution}/events",
                        headers=self.headers,
                        json=event.model_dump(mode="json"),
                    )
                except httpx2.TransportError:
                    continue
                receipt = Receipt.model_validate_json(response.raise_for_status().content)
                if receipt.sequence != event.sequence:
                    raise ValueError("Unexpected sequence")
                self.sequence = receipt.sequence
                return receipt
            raise ConnectionError("Runtime event not acknowledged")

    async def monitor(self) -> None:
        while True:
            await asyncio.sleep(5)
            await self.send(kind="heartbeat")


class EnvironmentPlugin(ABC):
    @abstractmethod
    def validate(self, settings: WorkerSettings) -> None: ...

    @abstractmethod
    async def execute(self, channel: Channel) -> HarnessResult: ...


class RuntimeWorker:
    def __init__(self, *, settings: WorkerSettings, runtime: EnvironmentPlugin) -> None:
        runtime.validate(settings=settings)

        self.settings = settings
        self.runtime = runtime
        self.registration = Registration(
            version=2,
            placement=settings.placement,
            worker=uuid4(),
            runtime=settings.name or DEFAULT_RUNTIME_NAMES[settings.harness],
            harness=settings.harness,
            models=settings.models,
        )

    async def once(self, client: httpx2.AsyncClient) -> bool:
        response = await client.post(
            "claim",
            json=self.registration.model_dump(mode="json"),
            headers={"Authorization": f"Bearer {self.settings.token.get_secret_value()}"},
        )
        if response.status_code == HTTPStatus.NO_CONTENT:
            return False
        assignment = Assignment.model_validate_json(response.raise_for_status().content)
        if (
            assignment.runtime != self.registration.runtime
            or assignment.model not in self.settings.models
            or assignment.placement != self.registration.placement
        ):
            raise ValueError("Assignment does not match the registered runtime, model or placement")
        channel = Channel(client=client, assignment=assignment)
        await channel.send(kind="started")
        try:
            async with asyncio.timeout(assignment.timeout):
                result = await self.runtime.execute(channel=channel)
        except (Exception, asyncio.CancelledError) as error:
            with suppress(Exception):
                await channel.send(
                    kind="cancelled" if isinstance(error, asyncio.CancelledError) else "failed"
                )
            raise
        await channel.send(kind="completed", result=result)
        return True

    async def serve(self) -> None:
        url = f"{self.settings.url}/plugins/{self.registration.runtime}/"
        draining = asyncio.Event()
        loop = asyncio.get_running_loop()
        loop.add_signal_handler(signal.SIGTERM, draining.set)
        try:
            await self.listen(url=url, draining=draining)
        finally:
            loop.remove_signal_handler(signal.SIGTERM)

    async def listen(self, url: str, draining: asyncio.Event) -> None:
        async with httpx2.AsyncClient(base_url=url, timeout=30, trust_env=False) as client:
            while not draining.is_set():
                try:
                    await self.once(client=client)
                except Exception as error:
                    logger.warning("Runtime Worker attempt failed (%s)", type(error).__name__)
                    await asyncio.sleep(2)
