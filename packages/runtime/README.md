# Tanuki runtime

Workers connect outbound to the [remote harness](../../tanuki/plugins/harnesses/remote/README.md) in core. Run the commands below from the repository root.

## Standalone PydanticAI

Core and the worker are independent applications. The root distribution keeps its existing name and import paths. Both applications depend on `tanuki-protocol`. Install the matching protocol wheel alongside each application when using release artifacts.

```python
from os import environ

from tanuki import Tanuki
from tanuki.plugins.harnesses.remote.plugin import RemoteHarness
from tanuki.plugins.harnesses.remote.schema import RuntimePool

app = Tanuki()
app.register(
    plugin=RemoteHarness(
        pool=RuntimePool(
            token=environ["TANUKI_WORKER_TOKEN"],
            models=(environ["BEDROCK_MODEL_ID"],),
        )
    )
)
api = app.api()
```

Set `TANUKI_WORKER_URL` to the core origin, `TANUKI_WORKER_TOKEN` to the matching secret and `TANUKI_WORKER_MODELS` to a JSON array of model IDs. Give only the worker the AWS credentials and region needed for inference. Run `uv run --package tanuki-runtime --extra pydantic-ai --extra bedrock python -m tanuki_runtime`. Select `remote:<model-id>` for a new conversation. A consuming application can instead pass a model factory to `PydanticHarness` to customize model settings by ID and thinking level. Existing in-process harnesses remain available during migration. Start a new conversation when switching harnesses.

## Isolation

Set a deployment floor with `RemoteHarness(minimum=..., pool=..., additional=...)` and a bot requirement in `config.isolation`. Both accept `harness` and `workspace` set to `isolated`, `network` set to `offline`, `filesystem` set to `ephemeral`, and a positive `timeout_seconds`. Unspecified constraints allow any placement. Network and filesystem requirements apply to commands. Model and MCP connections still require network access. A local directory is for trusted development only. A local shell can access the worker account and its credentials.

Assign each trusted pool its own token and exact placement. Set the same JSON in `TANUKI_WORKER_PLACEMENT`, for example `{"environment":"agentcore","workspace":"code_interpreter","offline":true}`. The default is local for both. The pool credential is the trust boundary. Core rejects claims that differ from the configured placement. The shortest applicable deadline wins. Local workspaces persist under the worker's workspace directory. The built-in Code Interpreter opens a fresh session and closes it on exit.

Install the worker's `agentcore`, `pydantic-ai` and model extras for AWS. Deploy `tanuki_runtime.host.application(base_url="https://core.example/plugins/remote/", harness=harness)` behind AgentCore Runtime's authenticated HTTP invocation endpoint on port 8080. Keep the host private. Set `TANUKI_WORKER_RUNTIME_ARN` on the dispatching worker. Each execution uses a separate runtime session. The host receives the assignment lease only. For offline workflow steps opt in on the host with `workflow=Interpreter(identifier="aws.codeinterpreter.v1")`, then configure `CodeInterpreterPlugin(workflow_code=True, workflow_runtime_arn=arn)` in core. The workflow policy and size checks remain in core.
