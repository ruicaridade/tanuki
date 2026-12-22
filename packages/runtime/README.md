# Tanuki runtime

Workers connect outbound to the [remote harness](../core/tanuki/plugins/harnesses/remote/README.md) in core. Run the commands below from the repository root.

## Standalone PydanticAI

Core and the worker are independent applications. Both applications depend on `tanuki-protocol`. Install the matching protocol wheel alongside each application when using release artifacts.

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

Set `TANUKI_WORKER_URL` to the core origin, `TANUKI_WORKER_TOKEN` to the matching secret and `TANUKI_WORKER_MODELS` to a JSON array of model IDs. Give only the worker the AWS credentials and region needed for inference. Run `uv run --package tanuki-runtime --extra pydantic-ai --extra bedrock python -m tanuki_runtime`. Select `bedrock:<model-id>` for a new conversation. A consuming application can instead pass a model factory to `PydanticHarness` to customize model settings by ID and thinking level. For Bedrock, pass `BedrockChoice` entries to `BedrockModels(choices=..., provider=...)` to map thinking levels to provider request fields and model profiles. The default worker uses the provider defaults. Set `TANUKI_BEDROCK_READ_TIMEOUT` to change the default read timeout of 900 seconds. Start a new conversation when switching runtimes.

## Named runtimes

A bot selects a runtime through its model ID, `<runtime>:<model>`. The default runtime names are `bedrock` for the PydanticAI worker, `claude` for Claude Code and `codex` for Codex. Override any of them with `name=` on the Core plugin and `TANUKI_WORKER_NAME` on the worker. Use a unique name of up to 63 lowercase letters, digits, hyphens or underscores, starting with a letter.

For two PydanticAI runtimes offering the same model, register both before creating the API.

```python
app = Tanuki()
for name, token in (("research", "RESEARCH_TOKEN"), ("engineering", "ENGINEERING_TOKEN")):
    app.register(
        plugin=RemoteHarness(
            name=name,
            pool=RuntimePool(token=environ[token], models=(environ["BEDROCK_MODEL_ID"],)),
        )
    )
api = app.api()
```

Run a worker for each runtime. Give both the same Core URL and unprefixed model list. Give each its own credentials and workspace directory.

```sh
TANUKI_WORKER_NAME=research TANUKI_WORKER_TOKEN="$RESEARCH_TOKEN" TANUKI_WORKER_WORKSPACE_DIR=workspaces/research uv run --package tanuki-runtime --extra pydantic-ai --extra bedrock python -m tanuki_runtime
TANUKI_WORKER_NAME=engineering TANUKI_WORKER_TOKEN="$ENGINEERING_TOKEN" TANUKI_WORKER_WORKSPACE_DIR=workspaces/engineering uv run --package tanuki-runtime --extra pydantic-ai --extra bedrock python -m tanuki_runtime
```

Choose `research / <model>` or `engineering / <model>` in the bot profile. Only workers registered for the selected runtime can claim the turn. Replicas can share a runtime name and pool credential. Use separate runtime names when bots need to target distinct accounts, regions or workspaces.

`TANUKI_WORKER_HARNESS` selects the implementation (`pydantic-ai`, `claude` or `codex`). The runtime name only controls routing. For example, an `anthropic` runtime using PydanticAI needs a worker configured with an Anthropic model factory. The built-in PydanticAI command uses Bedrock.

## Isolation

Set a deployment floor with `RemoteHarness(minimum=..., pool=..., additional=...)` and a bot requirement in `config.isolation`. Both accept `harness` and `workspace` set to `isolated`, `network` set to `offline`, `filesystem` set to `ephemeral`, and a positive `timeout_seconds`. Unspecified constraints allow any placement. Network and filesystem requirements apply to commands. Model and MCP connections still require network access. A local directory is for trusted development only. A local shell can access the worker account and its credentials.

Assign each trusted pool its own token and exact placement. Set the same JSON in `TANUKI_WORKER_PLACEMENT`, for example `{"environment":"agentcore","workspace":"code_interpreter","offline":true}`. The default is local for both. The pool credential is the trust boundary. Core rejects claims that differ from the configured placement. The shortest applicable deadline wins. Local workspaces persist under the worker's workspace directory. The built-in Code Interpreter opens a fresh session and closes it on exit.

## Runtime plugins

The Runtime Worker (`RuntimeWorker`) polls Core and hands each assignment to its configured environment. The command line selects the plugins from worker settings. A consuming application can also construct them directly.

```python
from pathlib import Path

from tanuki_runtime.app import RuntimeWorker, WorkerSettings
from tanuki_runtime.plugins.environments.local import LocalRuntime
from tanuki_runtime.plugins.harnesses.codex import Codex

settings = WorkerSettings(harness="codex")
runtime = LocalRuntime(harness=Codex(root=Path("workspaces/codex")))
worker = RuntimeWorker(settings=settings, runtime=runtime)
```

Run `await worker.serve()` in your async entry point. The worker checks the configured harness and placement before polling. Claude and Codex require a local environment and a local workspace. They use the filesystem of the worker process, which can run on a trusted host. Core rejects incompatible native pools at startup.

PydanticAI accepts a model factory and a workspace plugin. Choose the workspace at construction time. The worker opens it only for turns with file or shell tools.

```python
from pathlib import Path

from pydantic_ai.providers.bedrock import BedrockProvider

from tanuki_runtime.plugins.environments.local import LocalRuntime
from tanuki_runtime.plugins.harnesses.pydantic_ai import PydanticHarness
from tanuki_runtime.plugins.models.bedrock import BedrockModels
from tanuki_runtime.plugins.workspaces.local import LocalWorkspace

models = BedrockModels(provider=BedrockProvider())
runtime = LocalRuntime(
    harness=PydanticHarness(
        model=models.select,
        workspace=LocalWorkspace(root=Path("workspaces/bedrock")),
    )
)
```

A `pydantic-ai` harness must send `checkpoint` events that let another worker continue the turn from `assignment.resume`. Send one before any tool runs. Core rejects a tool call without a checkpoint or a call ID. See [recovery](../core/tanuki/plugins/harnesses/remote/README.md#recovery) for what Core does with them.

## Prices

The PydanticAI harness estimates what each request costs from the [genai-prices](https://github.com/pydantic/genai-prices) catalogue. Core uses the estimates for spending limits, the dashboard and the budget for workflow repairs. A model the catalogue doesn't know has no price. Newer Bedrock models often lack one, so give their prices yourself, in dollars per million tokens.

```python
from decimal import Decimal

from genai_prices.types import ModelPrice

harness = PydanticHarness(
    model=models.select,
    workspace=workspace,
    prices={"example.model-v1": ModelPrice(input_mtok=Decimal("3"), output_mtok=Decimal("15"))},
)
```

The key is the model ID from the worker's list, and your price wins over the catalogue. Set `cache_read_mtok` and `cache_write_mtok` too when the provider charges for them separately. The estimate leaves out the requests that summarize a long conversation.

## AgentCore Runtime

The Runtime Worker and the AgentCore host run in separate processes. Install the `agentcore` extra on the worker and configure `TANUKI_WORKER_HARNESS=pydantic-ai`, an AgentCore placement and `TANUKI_WORKER_RUNTIME_ARN`. The command line builds an `AgentCoreRuntime(arn=...)` and skips model and harness initialization. Give the Runtime Worker permission to invoke its runtime. Keep model credentials on the host.

The host accepts only subclasses of `PortableHarness`. Native harnesses cannot run there. Install `agentcore`, `pydantic-ai` and the provider extra on the host. For a Code Interpreter workspace, use the following application with the placement shown above.

```python
from pydantic_ai.providers.bedrock import BedrockProvider

from tanuki_runtime.plugins.environments.agentcore.host import AgentCoreHost
from tanuki_runtime.plugins.harnesses.pydantic_ai import PydanticHarness
from tanuki_runtime.plugins.models.bedrock import BedrockModels
from tanuki_runtime.plugins.workspaces.code_interpreter import CodeInterpreter

models = BedrockModels(provider=BedrockProvider())
host = AgentCoreHost(harness=PydanticHarness(model=models.select, workspace=CodeInterpreter()))
app = host.application(base_url="https://core.example")
```

Deploy the application behind AgentCore Runtime's authenticated HTTP invocation endpoint on port 8080. Keep the host private. Each execution uses a separate runtime session. The host receives the execution lease and checks the assignment against its workspace before running the harness. For offline workflow steps opt in separately with `host.application(base_url=..., workflow=CodeInterpreter())`, then configure `CodeInterpreterPlugin(workflow_code=True, workflow_runtime_arn=arn)` in Core. The workflow policy and size checks remain in Core.

## Claude Code and Codex workers

Register `ClaudeHarness` and `CodexHarness` from `tanuki.plugins.harnesses.remote.plugin` in the same way as `RemoteHarness`, with separate pool secrets and explicit model lists. By default their model IDs start with `claude:` and `codex:`. The worker's model list contains the suffixes only.

For personal dogfooding use a dedicated worker account, authenticate the provider's client there and run one of these commands with its matching URL, token and model list.

```sh
TANUKI_WORKER_HARNESS=claude uv run --package tanuki-runtime --extra claude python -m tanuki_runtime
TANUKI_WORKER_HARNESS=codex uv run --package tanuki-runtime python -m tanuki_runtime
```

Install Codex on PATH. Use a dedicated CODEX_HOME without extra servers, hooks or plugins. Claude uses the Agent SDK with a strict MCP configuration. Both use the provider's own authentication, so confirm the account and billing method locally. Tanuki never needs a copy of a login token. Keep personal subscription workers limited to their owner. Use credentials authorized for shared automation on hosted workers.

Native sessions store a provider reference. Keep each account on one worker with persistent session storage. Starting a worker on another machine does not migrate provider history. A new assignment gets a temporary bundle of shared, connected and bot skills in precedence order. The worker removes it at turn exit. Native steering is offered at tool boundaries. Native permissions follow each client's capabilities. Codex uses read-only or workspace-write mode and controls shell access separately. The clients can still see their own local configuration. Use trusted local accounts or a separately isolated host. Both native adapters reject a separate Code Interpreter workspace. Remote turns export registered Tanuki tools and skills. Core forwards authorized calls to [upstream MCP servers](../core/tanuki/plugins/README.md#tool-permissions). Their credentials stay in Core. Core has no access to the worker filesystem.

## Kubernetes

See [deploying workers](../../charts/tanuki/README.md) for scaling, persistent sessions, draining and revocation.

## Telemetry

Set `OTEL_EXPORTER_OTLP_ENDPOINT` on core. Core traces each harness attempt and each authorized Tanuki tool invocation. It counts them in `tanuki.harness.attempts` and `tanuki.tool.calls` using its own bot and execution context. A checkpoint replay can create another attempt without invoking a tool or consuming more tokens. The generic spans replace PydanticAI’s global auto-instrumentation.

Harnesses return usage in `HarnessResult`. Workers can also send `usage.updated` deltas with the existing execution ID and event sequence. Update core before workers. Core ignores retransmissions, excludes restored responses, and reconciles the deltas with the final total. Core publishes `tanuki.bot.requests`, `tanuki.bot.tokens` and, when supplied, `tanuki.bot.cost` when the attempt exits, including partial usage on failure. These numbers depend on provider reports. Native activity outside Tanuki and unreported consumption are invisible to core. Keep billing reconciliation and budget enforcement separate from telemetry.
