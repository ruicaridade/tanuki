import asyncio

from pydantic_ai.providers.bedrock import BedrockProvider

from tanuki_runtime.app import Worker, WorkerSettings
from tanuki_runtime.plugins.harnesses.pydantic_ai import PydanticHarness
from tanuki_runtime.plugins.models.bedrock import BedrockModels


def main() -> None:
    settings = WorkerSettings()
    models = BedrockModels(provider=BedrockProvider())
    worker = Worker(
        settings=settings, harness=PydanticHarness(model=models.select, root=settings.workspace_dir)
    )
    asyncio.run(worker.serve())


if __name__ == "__main__":
    main()
