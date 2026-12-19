import asyncio

lazy from pydantic_ai.providers.bedrock import BedrockProvider

from tanuki_runtime.app import HarnessPlugin, Worker, WorkerSettings
lazy from tanuki_runtime.plugins.harnesses.claude import Claude
lazy from tanuki_runtime.plugins.harnesses.codex import Codex
lazy from tanuki_runtime.plugins.harnesses.pydantic_ai import PydanticHarness
lazy from tanuki_runtime.plugins.models.bedrock import BedrockModels


def select(settings: WorkerSettings) -> HarnessPlugin:
    if settings.harness == "claude":
        return Claude(root=settings.workspace_dir)
    if settings.harness == "codex":
        return Codex(root=settings.workspace_dir)
    models = BedrockModels(provider=BedrockProvider())
    return PydanticHarness(model=models.select, root=settings.workspace_dir)


def main() -> None:
    settings = WorkerSettings()
    worker = Worker(settings=settings, harness=select(settings=settings))
    asyncio.run(worker.serve())


if __name__ == "__main__":
    main()
