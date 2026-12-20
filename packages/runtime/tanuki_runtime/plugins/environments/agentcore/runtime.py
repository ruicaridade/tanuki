from dataclasses import dataclass
from typing import override

from aiobotocore.config import AioConfig
from aiobotocore.session import AioSession

from tanuki_protocol.turns import HarnessResult
from tanuki_runtime.app import Channel, EnvironmentPlugin, WorkerSettings
from tanuki_runtime.plugins.environments.agentcore.schema import Invocation, Outcome


@dataclass(frozen=True, kw_only=True)
class AgentCoreRuntime(EnvironmentPlugin):
    arn: str

    @override
    def validate(self, settings: WorkerSettings) -> None:
        if (
            settings.harness != "pydantic-ai"
            or settings.placement.environment != "agentcore"
            or settings.runtime_arn != self.arn
        ):
            raise ValueError("Worker registration does not match the configured AgentCore Runtime")

    @override
    async def execute(self, channel: Channel) -> HarnessResult:
        job = channel.assignment
        if job.placement.environment != "agentcore":
            raise ValueError("AgentCore requires an AgentCore assignment")

        config = AioConfig(read_timeout=job.timeout, retries={"total_max_attempts": 1})
        async with AioSession().create_client("bedrock-agentcore", config=config) as client:
            invocation = Invocation(assignment=job, sequence=channel.sequence)
            response = await client.invoke_agent_runtime(
                agentRuntimeArn=self.arn,
                runtimeSessionId=str(job.execution),
                contentType="application/json",
                accept="application/json",
                payload=invocation.model_dump_json().encode(),
            )
            outcome = Outcome.model_validate_json(await response["response"].read())
            channel.sequence = outcome.sequence
            return outcome.result
