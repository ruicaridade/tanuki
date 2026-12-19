import asyncio

import httpx2
from fastapi import FastAPI, Response
from tanuki_protocol.isolation import WorkflowCommand, WorkflowOutput

from tanuki_runtime.app import Channel, HarnessPlugin, LocalEnvironment
from tanuki_runtime.plugins.environments.agentcore import Invocation, Outcome
from tanuki_runtime.plugins.workspaces.code_interpreter import Interpreter


def application(*, base_url: str, harness: HarnessPlugin, workflow: Interpreter | None = None) -> FastAPI:
    app = FastAPI()

    @app.get("/ping")
    async def ping() -> dict[str, str]:
        return {"status": "Healthy"}

    @app.post("/invocations", response_model=Outcome | WorkflowOutput)
    async def invoke(payload: Invocation | WorkflowCommand) -> Outcome | WorkflowOutput | Response:
        if isinstance(payload, WorkflowCommand):
            if workflow is None or not payload.offline or workflow.identifier != "aws.codeinterpreter.v1":
                return Response(status_code=403)
            async with workflow.open(session="workflow") as backend:
                response = await backend.run(command=payload.command, timeout=payload.timeout)
                return WorkflowOutput(
                    exit_code=response.exit_code, stdout=response.stdout, stderr=response.stderr
                )
        job = payload.assignment
        if job.placement.environment != "agentcore":
            return Response(status_code=403)
        async with (
            httpx2.AsyncClient(base_url=base_url, timeout=30, trust_env=False) as client,
            asyncio.timeout(job.timeout),
        ):
            channel = Channel(client=client, assignment=job)
            channel.sequence = payload.sequence
            result = await LocalEnvironment().execute(channel=channel, harness=harness)
            return Outcome(sequence=channel.sequence, result=result)

    return app
