import asyncio
import os
from collections import deque
from contextlib import suppress
from pathlib import Path
from typing import override

from pydantic import BaseModel, Field, JsonValue

from tanuki_protocol.turns import HarnessResult
from tanuki_runtime.app import Channel
from tanuki_runtime.plugins.harnesses.native import NativeHarness, Usage, result
from tanuki_runtime.skills import materialize


class RpcMessage(BaseModel):
    id: int | str | None = None
    method: str | None = None
    params: dict[str, JsonValue] = Field(default_factory=dict)
    result: dict[str, JsonValue] | None = None
    error: JsonValue = None


class Reference(BaseModel):
    id: str


class TurnReference(Reference):
    status: str | None = None


class Item(BaseModel):
    type: str
    text: str = ""
    phase: str | None = None


class Counts(BaseModel):
    input_tokens: int = Field(alias="inputTokens")
    output_tokens: int = Field(alias="outputTokens")
    cached: int = Field(alias="cachedInputTokens")
    written: int = Field(alias="cacheWriteInputTokens", default=0)


class Tokens(BaseModel):
    last: Counts
    total: Counts | None = None


class Update(BaseModel):
    thread: str | None = Field(alias="threadId", default=None)
    turn_id: str | None = Field(alias="turnId", default=None)
    turn: TurnReference | None = None
    item: Item | None = None
    tokens: Tokens | None = Field(alias="tokenUsage", default=None)


class Server:
    def __init__(self, process: asyncio.subprocess.Process) -> None:
        self.process = process
        self.pending: deque[RpcMessage] = deque()
        self.sequence = 0

    async def write(self, message: RpcMessage) -> None:
        stream = self.process.stdin
        if stream is None:
            raise ConnectionError("Missing app-server input")
        stream.write(message.model_dump_json(exclude_none=True).encode() + b"\n")
        await stream.drain()

    async def read(self) -> RpcMessage:
        stream = self.process.stdout
        if stream is None:
            raise ConnectionError("Missing app-server output")
        while line := await stream.readline():
            message = RpcMessage.model_validate_json(line)
            if message.id is None or message.method is None:
                return message
            await self.write(
                message=RpcMessage(id=message.id, error={"code": -32601, "message": "Request denied"})
            )
        raise ConnectionError("Codex disconnected")

    async def request(self, method: str, params: dict[str, JsonValue]) -> dict[str, JsonValue]:
        self.sequence += 1
        await self.write(message=RpcMessage(id=self.sequence, method=method, params=params))
        while True:
            message = await self.read()
            if message.id == self.sequence:
                if message.result is None:
                    raise RuntimeError(f"Codex rejected {method}")
                return message.result
            if message.method in {"item/completed", "turn/completed", "thread/tokenUsage/updated"}:
                self.pending.append(message)

    async def initialize(self, skills: Path) -> None:
        await self.request(
            method="initialize",
            params={
                "clientInfo": {"name": "tanuki", "title": "Tanuki", "version": "1"},
                "capabilities": {"experimentalApi": True},
            },
        )
        await self.write(message=RpcMessage(method="initialized"))
        await self.request(method="skills/extraRoots/set", params={"extraRoots": [str(skills)]})

    async def close(self) -> None:
        if self.process.returncode is None:
            with suppress(ProcessLookupError):
                self.process.terminate()
            try:
                async with asyncio.timeout(3):
                    await self.process.wait()
            except TimeoutError:
                self.process.kill()
                await self.process.wait()


def prompt(text: str) -> list[JsonValue]:
    return [{"type": "text", "text": text, "text_elements": []}]


async def start(server: Server, channel: Channel, folder: Path, instructions: str) -> tuple[str, str]:
    job = channel.assignment
    tools = job.builtin_tools
    config: dict[str, JsonValue] = {
        "features.shell_tool": "shell" in tools,
        "features.multi_agent": "subagent" in tools,
        "web_search": "live" if "web_fetch" in tools else "disabled",
    }
    if not job.isolated:
        config["mcp_servers.tanuki"] = {
            "url": channel.mcp_url,
            "http_headers": dict(channel.headers),
            "default_tools_approval_mode": "approve",
            "required": True,
        }
    params: dict[str, JsonValue] = {
        "model": job.model,
        "cwd": str(folder),
        "approvalPolicy": "never",
        "developerInstructions": instructions,
        "sandbox": "workspace-write" if tools.intersection({"edit", "write"}) else "read-only",
        "config": config,
    }
    method = "thread/start"
    if isinstance(job.state, str):
        params["threadId"] = job.state
        method = "thread/resume"
    elif job.isolated:
        params["ephemeral"] = True
    response = await server.request(method=method, params=params)
    thread = Reference.model_validate(response["thread"]).id
    response = await server.request(
        method="turn/start",
        params={"threadId": thread, "input": prompt(text=job.text), "outputSchema": job.output_schema},
    )
    return thread, Reference.model_validate(response["turn"]).id


async def collect(server: Server, channel: Channel, thread: str, turn: str) -> HarnessResult:
    texts = [channel.assignment.text]
    output = ""
    usage = Usage()
    requests = calls = 0
    previous: Counts | None = None
    while True:
        event = server.pending.popleft() if server.pending else await server.read()
        if event.method not in {"item/completed", "turn/completed", "thread/tokenUsage/updated"}:
            continue
        update = Update.model_validate(event.params)
        if update.thread != thread or update.turn_id not in {None, turn}:
            continue
        if update.tokens:
            if update.tokens.total is not None and previous == update.tokens.total:
                continue
            previous = update.tokens.total
            counts = update.tokens.last
            delta = Usage(
                input_tokens=counts.input_tokens,
                output_tokens=counts.output_tokens,
                cache_read_input_tokens=counts.cached,
                cache_creation_input_tokens=counts.written,
            )
            await channel.send(kind="usage.updated", usage=delta.summary(requests=1))
            usage.input_tokens += counts.input_tokens
            usage.output_tokens += counts.output_tokens
            usage.cache_read_input_tokens += counts.cached
            usage.cache_creation_input_tokens += counts.written
            requests += 1
            if requests > channel.assignment.request_limit:
                raise RuntimeError("Request limit exceeded")
        if item := update.item:
            if item.type == "agentMessage" and item.phase != "commentary":
                output = item.text
            if item.type in {"commandExecution", "mcpToolCall", "fileChange", "webSearch", "dynamicToolCall"}:
                calls += 1
                receipt = await channel.send(kind="steer")
                if receipt.steering:
                    await server.request(
                        method="turn/steer",
                        params={
                            "threadId": thread,
                            "expectedTurnId": turn,
                            "input": prompt(text="\n".join(receipt.steering)),
                        },
                    )
                    texts.extend(receipt.steering)
        if update.turn and update.turn.id == turn and event.method == "turn/completed":
            if update.turn.status != "completed":
                raise RuntimeError("Codex turn failed")
            return result(
                texts=texts,
                output=output,
                session=thread,
                requests=max(requests, 1),
                usage=usage,
                calls=calls,
            )


class Codex(NativeHarness):
    name = "codex"

    @override
    async def run(self, channel: Channel) -> HarnessResult:
        folder = await self.workspace(channel=channel)
        async with (
            materialize(job=channel.assignment) as skills,
            self.share(channel=channel, folder=folder) as instructions,
        ):
            process = await asyncio.create_subprocess_exec(
                "codex",
                "app-server",
                cwd=folder,
                env={key: value for key, value in os.environ.items() if not key.startswith("TANUKI_")},
                stdin=asyncio.subprocess.PIPE,
                stdout=asyncio.subprocess.PIPE,
                stderr=asyncio.subprocess.DEVNULL,
                limit=16 * 1024 * 1024,
            )
            server = Server(process=process)
            try:
                await server.initialize(skills=skills)
                thread, turn = await start(
                    server=server, channel=channel, folder=folder, instructions=instructions
                )
                try:
                    return await collect(server=server, channel=channel, thread=thread, turn=turn)
                except asyncio.CancelledError:
                    with suppress(Exception):
                        async with asyncio.timeout(2):
                            await server.request(
                                method="turn/interrupt", params={"threadId": thread, "turnId": turn}
                            )
                    raise
            finally:
                await server.close()
