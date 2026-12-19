import asyncio

lazy from pydantic_ai.providers.bedrock import BedrockProvider

from tanuki_runtime.app import EnvironmentPlugin, RuntimeWorker, WorkerSettings
from tanuki_runtime.plugins.environments.local import LocalRuntime
lazy from tanuki_runtime.plugins.environments.agentcore.runtime import AgentCoreRuntime
lazy from tanuki_runtime.plugins.harnesses.claude import Claude
lazy from tanuki_runtime.plugins.harnesses.codex import Codex
lazy from tanuki_runtime.plugins.harnesses.pydantic_ai import PydanticHarness
lazy from tanuki_runtime.plugins.models.bedrock import BedrockModels
lazy from tanuki_runtime.plugins.models.settings import BedrockSettings
lazy from tanuki_runtime.plugins.workspaces.code_interpreter import CodeInterpreter
lazy from tanuki_runtime.plugins.workspaces.local import LocalWorkspace


def select(settings: WorkerSettings) -> EnvironmentPlugin:
    if settings.runtime_arn is not None:
        return AgentCoreRuntime(arn=settings.runtime_arn)
    if settings.harness == "claude":
        return LocalRuntime(harness=Claude(root=settings.workspace_dir))
    if settings.harness == "codex":
        return LocalRuntime(harness=Codex(root=settings.workspace_dir))

    workspace = (
        CodeInterpreter()
        if settings.placement.workspace == "code_interpreter"
        else LocalWorkspace(root=settings.workspace_dir)
    )
    models = BedrockModels(provider=BedrockProvider(aws_read_timeout=BedrockSettings().read_timeout))
    return LocalRuntime(harness=PydanticHarness(model=models.select, workspace=workspace))


def main() -> None:
    settings = WorkerSettings()
    worker = RuntimeWorker(settings=settings, runtime=select(settings=settings))
    asyncio.run(worker.serve())


if __name__ == "__main__":
    main()
