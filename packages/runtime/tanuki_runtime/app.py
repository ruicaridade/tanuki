import asyncio
import logging
from abc import ABC, abstractmethod
from contextlib import suppress
from http import HTTPStatus
from typing import Literal
from urllib.parse import urlparse
from uuid import uuid4

import httpx2
from pydantic import Field, SecretStr, field_validator
from pydantic_settings import BaseSettings, SettingsConfigDict
from tanuki_protocol.runtime import Assignment, Receipt, Registration, RuntimeEvent
from tanuki_protocol.turns import HarnessResult

logger = logging.getLogger(__name__)


class WorkerSettings(BaseSettings):
    model_config = SettingsConfigDict(env_prefix="TANUKI_WORKER_")
    url: str
    token: SecretStr = Field(min_length=32)
    harness: Literal["remote"] = "remote"
    models: frozenset[str] = Field(min_length=1)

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
        kind: Literal["started", "steer", "heartbeat", "failed", "cancelled", "completed"],
        result: HarnessResult | None = None,
    ) -> Receipt:
        async with self.lock:
            event = RuntimeEvent(kind=kind, result=result, sequence=self.sequence + 1)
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


class HarnessPlugin(ABC):
    @abstractmethod
    async def run(self, channel: Channel) -> HarnessResult: ...


class Worker:
    def __init__(self, *, settings: WorkerSettings, harness: HarnessPlugin) -> None:
        self.settings = settings
        self.harness = harness
        self.registration = Registration(
            version=1, worker=uuid4(), harness=settings.harness, models=settings.models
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
        if assignment.model not in self.settings.models:
            raise ValueError("Worker does not offer this model")
        channel = Channel(client=client, assignment=assignment)
        await channel.send(kind="started")
        try:
            async with asyncio.timeout(assignment.timeout), asyncio.TaskGroup() as group:
                monitor = group.create_task(channel.monitor())
                result = await self.harness.run(channel=channel)
                monitor.cancel()
        except (Exception, asyncio.CancelledError) as error:
            with suppress(Exception):
                await channel.send(
                    kind="cancelled" if isinstance(error, asyncio.CancelledError) else "failed"
                )
            raise
        await channel.send(kind="completed", result=result)
        return True

    async def serve(self) -> None:
        url = f"{self.settings.url}/plugins/{self.registration.harness}/"
        async with httpx2.AsyncClient(base_url=url, timeout=30, trust_env=False) as client:
            while True:
                try:
                    await self.once(client=client)
                except Exception as error:
                    logger.warning("Worker attempt failed (%s)", type(error).__name__)
                    await asyncio.sleep(2)
