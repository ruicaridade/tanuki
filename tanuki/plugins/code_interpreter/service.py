import asyncio
import base64
import re
import shlex
from collections.abc import Mapping
from contextlib import suppress
from typing import TYPE_CHECKING, override
from uuid import uuid7

from botocore.exceptions import BotoCoreError, ClientError
from pydantic_ai.workspaces import (
    CommandResult,
    SupportsCommands,
    SupportsPlatform,
    WorkspaceBackend,
    WorkspaceCommand,
    WorkspaceError,
    WorkspacePlatform,
    WorkspaceRef,
    WorkspaceTimeoutError,
    WorkspaceUnavailableError,
)
from pydantic_ai.workspaces.protocol import validate_timeout

from tanuki.plugins.code_interpreter.errors import CodeInterpreterProvisionError
from tanuki.proto import WorkspaceProtocol

if TYPE_CHECKING:
    from types_aiobotocore_bedrock_agentcore import BedrockAgentCoreClient
    from types_aiobotocore_bedrock_agentcore.type_defs import CodeInterpreterResultTypeDef
    from types_aiobotocore_bedrock_agentcore_control import BedrockAgentCoreControlClient

PROVIDER = "agentcore-code-interpreter"
SECONDS_PER_MINUTE = 60
WORKING_DIR = "/opt/amazon/genesis1p-tools/var"
MISSING_RESOURCE = "ResourceNotFoundException"
CONFLICT = "ConflictException"
READY = "READY"
CREATE_FAILED = "CREATE_FAILED"
GONE = ("DELETING", "DELETED")
PUBLIC_NETWORK = "PUBLIC"
CUSTOM_INTERPRETERS = "CUSTOM"
PUBLIC_DESCRIPTION = "Tanuki bot sandboxes with internet access"
OFFLINE_FACT = "It has Python 3, Node.js and ripgrep, but no git and no internet access."
INTERNET_FACT = (
    "It has Python 3, Node.js and ripgrep, and internet access, so install anything else you need "
    "with pip or npm. It has no git binary: pip install dulwich and run python -m dulwich instead."
)
TIMED_OUT = 124
KILL_AFTER_SECONDS = 2
CLIENT_GRACE_SECONDS = 30
WATCH_SECONDS = 5
MARKER_DIR = "${TMPDIR:-/tmp}"
FRAME = re.compile(r"TANUKI:(\d+):([A-Za-z0-9+/=]*):([A-Za-z0-9+/=]*)")
ENV_NAME = re.compile(r"^[A-Za-z_][A-Za-z0-9_]*$")


class CodeInterpreterWorkspace(WorkspaceBackend, SupportsCommands, SupportsPlatform):
    def __init__(
        self,
        client: BedrockAgentCoreClient,
        identifier: str,
        timeout: int,
        session_id: str | None,
        checked: bool = False,
    ) -> None:
        self.client = client
        self.identifier = identifier
        self.timeout = timeout
        self.session_id = session_id
        self.checked = checked or session_id is None
        self.lock = asyncio.Lock()
        self.stopping: set[asyncio.Task[None]] = set()

    @property
    @override
    def ref(self) -> WorkspaceRef | None:
        return None if self.session_id is None else WorkspaceRef(provider=PROVIDER, id=self.session_id)

    @property
    @override
    def workspace_platform(self) -> WorkspacePlatform:
        return "posix"

    @override
    async def working_dir(self) -> str:
        await self._session()
        return WORKING_DIR

    @override
    async def run(
        self,
        command: WorkspaceCommand,
        *,
        shell: bool = False,
        env: Mapping[str, str] | None = None,
        timeout: float | None = None,
    ) -> CommandResult:
        validate_timeout(timeout)
        script = _script(command=command, shell=shell)
        marker = f"{MARKER_DIR}/tanuki-{uuid7().hex}"
        framed = _frame(script=script, env=env or {}, timeout=timeout, marker=marker)
        session_id = await self._session()

        try:
            async with asyncio.timeout(None if timeout is None else timeout + CLIENT_GRACE_SECONDS):
                output = await self._watched(session_id=session_id, command=framed)
        except TimeoutError as error:
            raise WorkspaceTimeoutError(f"the command ran longer than {timeout} seconds") from error
        except asyncio.CancelledError:
            self._stop_later(session_id=session_id, marker=marker)
            raise

        match = FRAME.search(output)

        if match is None:
            raise WorkspaceError(f"the sandbox returned no command result: {output[-500:]!r}")

        exit_code = int(match.group(1))
        stdout = _decode(text=match.group(2))
        stderr = _decode(text=match.group(3))

        if timeout is not None and exit_code == TIMED_OUT:
            raise WorkspaceTimeoutError(
                f"the command ran longer than {timeout} seconds", stdout=stdout, stderr=stderr
            )

        return CommandResult(exit_code=exit_code, stdout=stdout, stderr=stderr)

    async def close(self) -> None:
        if self.session_id is not None:
            with suppress(ClientError, BotoCoreError):
                await self.client.stop_code_interpreter_session(
                    codeInterpreterIdentifier=self.identifier, sessionId=self.session_id
                )
            self.session_id = None

    async def _session(self) -> str:
        async with self.lock:
            if self.session_id is None:
                try:
                    response = await self.client.start_code_interpreter_session(
                        codeInterpreterIdentifier=self.identifier, sessionTimeoutSeconds=self.timeout
                    )
                except ClientError as error:
                    code = error.response.get("Error", {}).get("Code")
                    raise WorkspaceError(
                        f"the sandbox session couldn't start ({code or type(error).__name__})"
                    ) from error
                except BotoCoreError as error:
                    raise WorkspaceError(
                        f"the sandbox session couldn't start ({type(error).__name__})"
                    ) from error

                self.session_id = response["sessionId"]

            if not self.checked:
                if not await _alive(
                    client=self.client, identifier=self.identifier, session_id=self.session_id
                ):
                    raise WorkspaceUnavailableError(f"sandbox session {self.session_id} is gone")

                self.checked = True

            return self.session_id

    async def _watched(self, session_id: str, command: str) -> str:
        execution = asyncio.ensure_future(self._execute(session_id=session_id, command=command))
        watch = asyncio.ensure_future(self._watch(session_id=session_id))

        try:
            await asyncio.wait({execution, watch}, return_when=asyncio.FIRST_COMPLETED)
        finally:
            for task in (execution, watch):
                task.cancel()

        if not execution.done() or execution.cancelled():
            raise WorkspaceUnavailableError(f"sandbox session {session_id} is gone")

        return execution.result()

    async def _watch(self, session_id: str) -> None:
        while True:
            await asyncio.sleep(WATCH_SECONDS)

            if not await _alive(client=self.client, identifier=self.identifier, session_id=session_id):
                return

    def _stop_later(self, session_id: str, marker: str) -> None:
        task = asyncio.create_task(self._stop(session_id=session_id, marker=marker))
        self.stopping.add(task)
        task.add_done_callback(self.stopping.discard)

    async def _stop(self, session_id: str, marker: str) -> None:
        with suppress(WorkspaceError, ClientError):
            await self._execute(
                session_id=session_id,
                command=f'kill -KILL -- -"$(cat {marker}.pid)" 2>/dev/null; rm -f {marker}.pid',
            )

    async def _execute(self, session_id: str, command: str) -> str:
        try:
            response = await self.client.invoke_code_interpreter(
                codeInterpreterIdentifier=self.identifier,
                sessionId=session_id,
                name="executeCommand",
                arguments={"command": command},
            )
            results: list[CodeInterpreterResultTypeDef] = []

            async for event in response["stream"]:
                if "resourceNotFoundException" in event:
                    raise WorkspaceUnavailableError(f"sandbox session {session_id} is gone")

                result = event.get("result")

                if result is not None:
                    results.append(result)
        except ClientError as error:
            code = error.response.get("Error", {}).get("Code")

            if code == MISSING_RESOURCE:
                raise WorkspaceUnavailableError(f"sandbox session {session_id} is gone") from error

            raise WorkspaceError(f"the sandbox call failed ({code or type(error).__name__})") from error
        except BotoCoreError as error:
            raise WorkspaceError(f"the sandbox call failed ({type(error).__name__})") from error

        return "\n".join(_result_text(result=result) for result in results)


class CodeInterpreterSandbox(WorkspaceProtocol):
    def __init__(self, client: BedrockAgentCoreClient, identifier: str, timeout: int, internet: bool) -> None:
        self.client = client
        self.identifier = identifier
        self.timeout = timeout
        self.internet = internet

    @override
    async def attach(self, workspace_id: str | None) -> WorkspaceBackend:
        live = workspace_id is not None and await _alive(
            client=self.client, identifier=self.identifier, session_id=workspace_id
        )
        return CodeInterpreterWorkspace(
            client=self.client,
            identifier=self.identifier,
            timeout=self.timeout,
            session_id=workspace_id if live else None,
            checked=True,
        )

    @override
    def workspace_id(self, backend: WorkspaceBackend) -> str | None:
        ref = backend.ref
        return None if ref is None or ref.provider != PROVIDER else ref.id

    @override
    def facts(self) -> list[str]:
        return [
            "Your shell and file tools work in a Linux sandbox of your own for this conversation.",
            INTERNET_FACT if self.internet else OFFLINE_FACT,
            f"It ends at most {self.timeout // SECONDS_PER_MINUTE} minutes after it starts, "
            "and its files go with it.",
        ]


class CodeInterpreterProvisioner:
    def __init__(
        self, client: BedrockAgentCoreControlClient, ready_timeout: float, poll_interval: float
    ) -> None:
        self.client = client
        self.ready_timeout = ready_timeout
        self.poll_interval = poll_interval

    async def ensure_public(self, name: str) -> str:
        interpreter_id = await self._find(name=name)

        if interpreter_id is None:
            interpreter_id = await self._create(name=name)

        return await self._ready(name=name, interpreter_id=interpreter_id)

    async def _find(self, name: str) -> str | None:
        paginator = self.client.get_paginator("list_code_interpreters")

        async for page in paginator.paginate(type=CUSTOM_INTERPRETERS):
            for summary in page["codeInterpreterSummaries"]:
                if summary["name"] == name and summary["status"] not in GONE:
                    return summary["codeInterpreterId"]

        return None

    async def _create(self, name: str) -> str:
        try:
            created = await self.client.create_code_interpreter(
                name=name,
                description=PUBLIC_DESCRIPTION,
                networkConfiguration={"networkMode": PUBLIC_NETWORK},
            )
        except ClientError as error:
            if error.response.get("Error", {}).get("Code") != CONFLICT:
                raise CodeInterpreterProvisionError(name=name, reason=str(error)) from error

            existing = await self._find(name=name)

            if existing is None:
                raise CodeInterpreterProvisionError(name=name, reason=str(error)) from error

            return existing

        return created["codeInterpreterId"]

    async def _ready(self, name: str, interpreter_id: str) -> str:
        async with asyncio.timeout(self.ready_timeout):
            while True:
                found = await self.client.get_code_interpreter(codeInterpreterId=interpreter_id)

                if found["networkConfiguration"]["networkMode"] != PUBLIC_NETWORK:
                    raise CodeInterpreterProvisionError(name=name, reason="it exists without internet access")

                if found["status"] == READY:
                    return interpreter_id

                if found["status"] == CREATE_FAILED:
                    raise CodeInterpreterProvisionError(
                        name=name, reason=found.get("failureReason") or "AWS couldn't create it"
                    )

                await asyncio.sleep(self.poll_interval)


async def _alive(client: BedrockAgentCoreClient, identifier: str, session_id: str) -> bool:
    try:
        response = await client.get_code_interpreter_session(
            codeInterpreterIdentifier=identifier, sessionId=session_id
        )
    except ClientError as error:
        if error.response.get("Error", {}).get("Code") == MISSING_RESOURCE:
            return False
        raise

    return response["status"] == READY


def _script(command: WorkspaceCommand, shell: bool) -> str:
    if shell and not isinstance(command, str):
        raise TypeError("a shell command must be a string")

    if not shell and isinstance(command, str):
        raise TypeError("a command without shell=True must be an argv sequence")

    return command if isinstance(command, str) else shlex.join(command)


def _frame(script: str, env: Mapping[str, str], timeout: float | None, marker: str) -> str:
    if any(ENV_NAME.match(name) is None for name in env):
        raise ValueError("environment variable names must be shell identifiers")

    assignments = " ".join(shlex.quote(f"{name}={value}") for name, value in env.items())
    limit = "" if timeout is None else f"timeout -k {KILL_AFTER_SECONDS} {timeout} "
    run = f"{limit}env {assignments} sh -c {shlex.quote(script)}"
    return (
        "out=$(mktemp) && err=$(mktemp) || exit 1; "
        f'cd {WORKING_DIR} && {{ setsid {run} >"$out" 2>"$err" </dev/null & '
        f"echo $! > {marker}.pid; wait $!; }}; code=$?; rm -f {marker}.pid; "
        'printf "TANUKI:%s:%s:%s\\n" "$code" "$(base64 -w0 "$out")" "$(base64 -w0 "$err")"; '
        'rm -f "$out" "$err"; exit 0'
    )


def _decode(text: str) -> str:
    return base64.b64decode(text).decode(errors="replace")


def _result_text(result: CodeInterpreterResultTypeDef) -> str:
    structured = result.get("structuredContent", {})
    streams = [structured.get("stdout", ""), structured.get("stderr", "")]
    content = [block.get("text", "") for block in result.get("content", [])]
    return "\n".join([*streams, *content])
