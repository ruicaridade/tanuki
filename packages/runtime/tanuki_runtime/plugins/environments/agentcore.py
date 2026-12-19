from typing import override

from aiobotocore.config import AioConfig
from aiobotocore.session import AioSession
from tanuki_protocol.runtime import Assignment
from tanuki_protocol.turns import HarnessResult, Schema

from tanuki_runtime.app import Channel, EnvironmentPlugin, HarnessPlugin


class Invocation(Schema):
    assignment: Assignment
    sequence: int


class Outcome(Schema):
    result: HarnessResult
    sequence: int


class AgentCoreEnvironment(EnvironmentPlugin):
    def __init__(self, arn: str) -> None:
        self.arn = arn

    @override
    async def execute(self, channel: Channel, harness: HarnessPlugin) -> HarnessResult:
        job = channel.assignment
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
