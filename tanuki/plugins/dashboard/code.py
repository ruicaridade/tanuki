from pydantic import TypeAdapter, ValidationError
from pydantic_ai.workspaces import SupportsCommands, WorkspaceError

from tanuki.lib.plugin import SandboxPlugin
from tanuki.plugins.dashboard.schema import CodeStep
from tanuki.schema.workflow import WorkflowInput, WorkflowInvocation, WorkflowResult

INPUTS = TypeAdapter(tuple[WorkflowInput, ...])
MAX_BYTES = 65536
CALL = """
import json, sys
value = main(json.loads(sys.argv[1]))
print(json.dumps({"text": value} if isinstance(value, str) else value, allow_nan=False))
"""


async def run_code(
    sandbox: SandboxPlugin | None, invocation: WorkflowInvocation, step: CodeStep
) -> WorkflowResult | None:
    payload = INPUTS.dump_json(invocation.inputs)
    if not sandbox or sandbox.workflow_code != step.policy or len(payload) > MAX_BYTES:
        return None
    try:
        async with sandbox.workflow_workspace() as workspace:
            if not isinstance(workspace, SupportsCommands):
                return None

            response = await workspace.run(
                command=["python3", "-I", "-c", step.source + CALL, payload.decode()],
                timeout=step.policy.timeout_seconds,
            )
    except WorkspaceError:
        return None
    if response.exit_code != 0 or len(response.stdout.encode()) > MAX_BYTES:
        return None

    try:
        return WorkflowResult.model_validate_json(response.stdout)
    except ValidationError:
        return None
