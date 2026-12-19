from collections.abc import Mapping
from dataclasses import dataclass
from pathlib import Path
from typing import override

import anyio
from pydantic import TypeAdapter, ValidationError

from tanuki.errors.workspace import WorkspaceError
from tanuki.lib.plugin import SandboxPlugin
from tanuki.plugins.automation.workflows.proto import WorkflowCodeProtocol
from tanuki.plugins.automation.workflows.schema import CodeStep, RunnerOption
from tanuki.proto import SupportsCommands
from tanuki.schema.workflow import WorkflowInput, WorkflowInvocation, WorkflowResult

INPUTS = TypeAdapter(tuple[WorkflowInput, ...])
MAX_BYTES = 65536


@dataclass(frozen=True)
class WorkflowRunner:
    option: RunnerOption
    command: tuple[str, ...]
    program: Path

    async def arguments(self, *, source: str, inputs: str) -> list[str]:
        program = await anyio.Path(self.program).read_text(encoding="utf-8")
        return [*self.command, program, source, inputs]


PYTHON = WorkflowRunner(
    option=RunnerOption(
        language="python",
        label="Python 3",
        template='def main(inputs):\n    return inputs[0]["result"]',
    ),
    command=("python3", "-I", "-c"),
    program=Path(__file__).parent / "runners" / "python.py",
)

type Runners = Mapping[str, WorkflowRunner]


class SandboxExecutor(WorkflowCodeProtocol):
    def __init__(self, *, runners: Runners, sandbox: SandboxPlugin | None) -> None:
        self.runners = runners
        self.sandbox = sandbox

    @override
    def supports(self, step: CodeStep) -> bool:
        return (
            step.language in self.runners
            and self.sandbox is not None
            and self.sandbox.workflow_code == step.policy
        )

    @override
    async def run(self, step: CodeStep, invocation: WorkflowInvocation) -> WorkflowResult | None:
        payload = INPUTS.dump_json(invocation.inputs)
        if not self.sandbox or not self.supports(step=step) or len(payload) > MAX_BYTES:
            return None

        runner = self.runners[step.language]
        try:
            async with self.sandbox.workflow_workspace() as workspace:
                if not isinstance(workspace, SupportsCommands):
                    return None

                response = await workspace.run(
                    command=await runner.arguments(source=step.source, inputs=payload.decode()),
                    timeout=step.policy.timeout_seconds,
                )
        except WorkspaceError, OSError:
            return None

        if response.exit_code != 0 or len(response.stdout.encode()) > MAX_BYTES:
            return None

        try:
            return WorkflowResult.model_validate_json(response.stdout)
        except ValidationError:
            return None
