import asyncio
from dataclasses import dataclass

import httpx2
from fastapi import FastAPI, Response

from tanuki_protocol.isolation import WorkflowCommand, WorkflowOutput
from tanuki_runtime.app import Channel
from tanuki_runtime.plugins.environments.agentcore.schema import Invocation, Outcome
from tanuki_runtime.plugins.harnesses.base import PortableHarness
lazy from tanuki_runtime.plugins.workspaces.code_interpreter import CodeInterpreter


@dataclass(frozen=True, kw_only=True)
class AgentCoreHost:
    harness: PortableHarness

    def __post_init__(self) -> None:
        if not isinstance(self.harness, PortableHarness):
            raise TypeError("AgentCore requires a portable harness")

    def application(self, *, base_url: str, workflow: CodeInterpreter | None = None) -> FastAPI:
        app = FastAPI()

        @app.get("/ping")
        async def ping() -> dict[str, str]:
            return {"status": "Healthy"}

        @app.post("/invocations", response_model=Outcome | WorkflowOutput)
        async def invoke(payload: Invocation | WorkflowCommand) -> Outcome | WorkflowOutput | Response:
            if isinstance(payload, WorkflowCommand):
                if workflow is None or not payload.offline or not workflow.offline:
                    return Response(status_code=403)
                async with workflow.open(session="workflow") as backend:
                    response = await backend.run(command=payload.command, timeout=payload.timeout)
                    return WorkflowOutput(
                        exit_code=response.exit_code, stdout=response.stdout, stderr=response.stderr
                    )
            job = payload.assignment
            if job.placement.environment != "agentcore" or not self.harness.supports_workspace(
                placement=job.placement
            ):
                return Response(status_code=403)
            async with (
                httpx2.AsyncClient(
                    base_url=f"{base_url.rstrip('/')}/plugins/{job.runtime}/", timeout=30, trust_env=False
                ) as client,
                asyncio.timeout(job.timeout),
            ):
                channel = Channel(client=client, assignment=job)
                channel.sequence = payload.sequence
                result = await self.harness.run_monitored(channel=channel)
                return Outcome(sequence=channel.sequence, result=result)

        return app
