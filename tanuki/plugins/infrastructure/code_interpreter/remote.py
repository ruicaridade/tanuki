from collections.abc import Mapping
from typing import override
from uuid import uuid4

from aiobotocore.config import AioConfig
from aiobotocore.session import AioSession
from tanuki_protocol.isolation import WorkflowCommand, WorkflowOutput

from tanuki.errors.workspace import WorkspaceError
from tanuki.proto import SupportsCommands, WorkspaceCommand


class RemoteCommands(SupportsCommands):
    def __init__(self, *, arn: str, timeout_seconds: int) -> None:
        self.arn = arn
        self.timeout_seconds = timeout_seconds

    @property
    @override
    def ref(self) -> None:
        return None

    @override
    async def working_dir(self) -> str:
        raise WorkspaceError("A workflow has no persistent directory")

    @override
    async def run(
        self,
        command: WorkspaceCommand,
        *,
        shell: bool = False,
        env: Mapping[str, str] | None = None,
        timeout: float | None = None,
    ) -> WorkflowOutput:
        if shell or env is not None or isinstance(command, str) or timeout != self.timeout_seconds:
            raise WorkspaceError("Unsupported workflow command")
        payload = WorkflowCommand(command=list(command), offline=True, timeout=self.timeout_seconds)
        config = AioConfig(read_timeout=self.timeout_seconds + 30, retries={"total_max_attempts": 1})
        async with AioSession().create_client("bedrock-agentcore", config=config) as client:
            response = await client.invoke_agent_runtime(
                agentRuntimeArn=self.arn,
                runtimeSessionId=str(uuid4()),
                contentType="application/json",
                accept="application/json",
                payload=payload.model_dump_json().encode(),
            )
            return WorkflowOutput.model_validate_json(await response["response"].read())
