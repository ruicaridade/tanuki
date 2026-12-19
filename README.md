# Tanuki

Tanuki is a Python framework for building AI bots that react to events, run on schedules and resume interrupted workflows. Your application chooses the models, tools and integrations.

## Setup

Choose a [release](https://github.com/ruicaridade/tanuki/releases) and install its wheel in your Python 3.15+ project. The wheel includes the compiled dashboard and database migrations.

```sh
version=0.1.0
uv add --raw "tanuki @ https://github.com/ruicaridade/tanuki/releases/download/v${version}/tanuki-${version}-py3-none-any.whl"
```

Include the extras your plugins need, for example `tanuki[bedrock,slack]` in place of `tanuki`. Commit `pyproject.toml` and `uv.lock` together and use `uv sync --locked` in deployment builds. To upgrade, run the same command with the new version and review the lockfile changes.

Set `TANUKI_DATABASE_URL` to a PostgreSQL URL using `postgresql+asyncpg`, supply a persistent random `TANUKI_SECRET_KEY` and run `uv run tanuki-migrate`.

```python
from tanuki import HarnessPlugin, ModelPlugin, Tanuki


def create_app(provider: ModelPlugin | HarnessPlugin) -> Tanuki:
    app = Tanuki(plugins=["activity", "chat", "workflows", "dashboard"])
    app.register(plugin=provider)
    return app
```

Use `Tanuki()` with `TANUKI_PLUGINS=activity,chat,workflows,dashboard` to choose installed plugins at deployment. Pass a [model provider or a harness that offers models](tanuki/lib/plugin.py) to `create_app`. Register an identity plugin for sign-in. Call `app.run()` to start the server or `app.api()` to get the FastAPI application.

## Plugins

Browse the [plugin directory](tanuki/plugins/README.md) by category. Python imports include the category, while registered plugin names and bot model IDs stay the same.

A harness runs the agent loop. A model provider supplies models to a harness. For example, [Bedrock](tanuki/plugins/models/bedrock/README.md) automatically registers [PydanticAI](tanuki/plugins/harnesses/pydantic_ai/README.md). Apps that use only another harness can install Tanuki without PydanticAI.

## Extending Tanuki

Clone this repository alongside your app and point your coding agent at [AGENTS.md](AGENTS.md). The [repository skills](.agents/skills) guide it through the source and [existing plugins](tanuki/plugins) to build your extension.

## Deploy

Build your application's image and run one worker. Stop the previous worker before applying migrations. For Kubernetes, use the [Helm chart](charts/tanuki) with your image and [settings](charts/tanuki/values.yaml).

## Development

Install uv, Node.js 24, Docker and Helm. Run `make setup`, then `make db` and `make migrate` for local PostgreSQL. Use `make check` to verify changes and `make build` to package Tanuki with the [dashboard](tanuki/plugins/interfaces/dashboard/README.md).

## Releases

Every push to `main` that passes CI publishes a wheel and a source distribution on GitHub Releases. The tag points to the commit that was built. Pull requests build both packages without publishing.

During early access, [pyproject.toml](pyproject.toml) records the base version `0.1.0`. CI counts first-parent commits since `v0.1.0` to set the patch number in the build. Reruns keep the same version. A push with multiple commits or a failed build can leave gaps. Applications stay on their pinned release until you upgrade them.

## External tool access

Enable the stateless Streamable HTTP endpoint at `POST /mcp` by supplying `TanukiSettings.mcp_grants` or the JSON array `TANUKI_MCP_GRANTS`. Each entry binds a distinct random bearer token of at least 32 characters to an existing `user_id` UUID, a `bot` name and an explicit `tools` list. Keep tokens in deployment secrets. Use HTTPS outside loopback and send the token in the Authorization header.

A client can list and invoke the intersection of that grant and the bot's available tools. Tanuki checks access on every request. Paused bots, tools requiring turn approval and browser origins are excluded. Tool calls use the bot's assigned integration accounts. Start with `geppetto` and `["list_bots","list_models"]`. A deployment without model providers can serve tools. Its new built-in bot has no executable model until a provider is registered.

### Remote turns

Register a remote harness with a configured model list and a dedicated pool secret of at least 32 characters. The catalogue stays available while workers are offline. A worker posts its registration to `/plugins/remote/claim` and long polls for one assignment. Each assignment gets a new bearer credential for its own `/{execution}/events` and `/{execution}/mcp` routes. Serve these routes over TLS or loopback. The assignment contains no database credentials or plugin secrets.

Core serializes callbacks in the original turn workflow. Retry an interrupted event submission with the same sequence and payload. Steering and MCP calls are deduplicated for that assignment, and the latest 256 completion acknowledgements survive worker disconnects while core stays up. A completed checkpoint can restore the transcript and participants after a core restart. An interrupted dispatch with an unknown outcome requires reconciliation. The single core replica owns live leases. Managed MCP calls can wait for an approval decision within the turn and client deadlines. The PydanticAI worker reserves requests through core. Native workers reject request limits, and all workers reject dollar limits until provider-specific pricing is available.

### Standalone PydanticAI

Core and the worker are independent applications. The root distribution keeps its existing name and import paths. Both applications depend on `tanuki-protocol`. Install the matching protocol wheel alongside each application when using release artifacts.

```python
from os import environ

from tanuki import Tanuki
from tanuki.plugins.harnesses.remote.plugin import RemoteHarness
from tanuki.plugins.harnesses.remote.schema import RuntimePool

app = Tanuki()
app.register(plugin=RemoteHarness(pool=RuntimePool(
    token=environ["TANUKI_WORKER_TOKEN"],
    models=(environ["BEDROCK_MODEL_ID"],),
)))
api = app.api()
```

Set `TANUKI_WORKER_URL` to the core origin, `TANUKI_WORKER_TOKEN` to the matching secret and `TANUKI_WORKER_MODELS` to a JSON array of model IDs. Give only the worker the AWS credentials and region needed for inference. Run `uv run --package tanuki-runtime --extra pydantic-ai --extra bedrock python -m tanuki_runtime`. Select `remote:<model-id>` for a new conversation. A consuming application can instead pass a model factory to `PydanticHarness` to customize model settings by ID and thinking level. Existing in-process harnesses remain available during migration. Start a new conversation when switching harnesses.

### Isolation

Set a deployment floor with `RemoteHarness(minimum=..., pool=..., additional=...)` and a bot requirement in `config.isolation`. Both accept `harness` and `workspace` set to `isolated`, `network` set to `offline`, `filesystem` set to `ephemeral`, and a positive `timeout_seconds`. Unspecified constraints allow any placement. Network and filesystem requirements apply to commands. Model and MCP connections still require network access. A local directory is for trusted development only. A local shell can access the worker account and its credentials.

Assign each trusted pool its own token and exact placement. Set the same JSON in `TANUKI_WORKER_PLACEMENT`, for example `{"environment":"agentcore","workspace":"code_interpreter","offline":true}`. The default is local for both. The pool credential is the trust boundary. Core rejects claims that differ from the configured placement. The shortest applicable deadline wins. Local workspaces persist under the worker's workspace directory. The built-in Code Interpreter opens a fresh session and closes it on exit.

Install the worker's `agentcore`, `pydantic-ai` and model extras for AWS. Deploy `tanuki_runtime.host.application(base_url="https://core.example/plugins/remote/", harness=harness)` behind AgentCore Runtime's authenticated HTTP invocation endpoint on port 8080. Keep the host private. Set `TANUKI_WORKER_RUNTIME_ARN` on the dispatching worker. Each execution uses a separate runtime session. The host receives the assignment lease only. For offline workflow steps opt in on the host with `workflow=Interpreter(identifier="aws.codeinterpreter.v1")`, then configure `CodeInterpreterPlugin(workflow_code=True, workflow_runtime_arn=arn)` in core. The workflow policy and size checks remain in core.

### Claude Code and Codex workers

Register `ClaudeHarness` and `CodexHarness` from `tanuki.plugins.harnesses.remote.plugin` in the same way as `RemoteHarness`, with separate pool secrets and explicit model lists. Their model IDs start with `claude:` and `codex:`. The worker's model list contains the suffixes only.

For personal dogfooding use a dedicated worker account, authenticate the provider's client there and run one of these commands with its matching URL, token and model list.

```sh
TANUKI_WORKER_HARNESS=claude uv run --package tanuki-runtime --extra claude python -m tanuki_runtime
TANUKI_WORKER_HARNESS=codex uv run --package tanuki-runtime python -m tanuki_runtime
```

Install Codex on PATH. Use a dedicated CODEX_HOME without extra servers, hooks or plugins. Claude uses the Agent SDK with a strict MCP configuration. Both use the provider's own authentication, so confirm the account and billing method locally. Tanuki never needs a copy of a login token. Keep personal subscription workers limited to their owner. Use credentials authorized for shared automation on hosted workers.

Native sessions store a provider reference. Keep each account on one worker with persistent session storage. Starting a worker on another machine does not migrate provider history. A new assignment gets a temporary bundle of shared, connected and bot skills in precedence order. The worker removes it at turn exit. Native steering is offered at tool boundaries. Native permissions follow each client's capabilities. Codex uses read-only or workspace-write mode and controls shell access separately. The clients can still see their own local configuration. Use trusted local accounts or a separately isolated host. Both native adapters reject a separate Code Interpreter workspace. Remote turns export registered Tanuki tools and skills. Plugin-provided shell credentials and additional third-party MCP servers stay in core.

### Deploying workers

Keep core at one replica. Configure its pools in the consuming application. The Helm chart accepts independent worker deployments, each with a dedicated image, existing token Secret and optional service account. The Secret must have a `token` key matching that pool. Workers receive no core database configuration. Publish the worker routes over a trusted HTTPS path that supports long polling. Allow the worker to reach core through your ingress and network policy.

```yaml
workers:
  - name: assistants
    image: registry.example/tanuki-runtime:1
    harness: remote
    replicas: 2
    url: https://core.example
    secretName: assistants-worker
    models: ["my-model-id"]
    placement:
      environment: local
      workspace: code_interpreter
      offline: true
```

Install the matching runtime extras in the image. Use a separate existing volume named by `claimName` for each native account. Keep a single replica for native clients or persistent local directories. Scale independent PydanticAI workers with disposable workspaces. Administrative controls are on the bot profile for the selected harness. Each process has one slot. Drain stops new claims and leaves the current turn running. Wait for it to finish before upgrading. SIGTERM also stops polling after the current request. Set `gracePeriod` above the longest turn plus the claim timeout.

Worker registrations and controls are local to the running core process. Revoking a registration invalidates its live lease. To remove access permanently rotate that pool's secret and restart core after draining. For personal workers, keep access to the deployment and connected channels limited to the account owner. Never provision a personal login into a shared worker image.

### Telemetry

Set `OTEL_EXPORTER_OTLP_ENDPOINT` on core. Core traces each harness attempt and each authorized Tanuki tool invocation. It counts them in `tanuki.harness.attempts` and `tanuki.tool.calls` using its own bot and execution context. A checkpoint replay can create another attempt without invoking a tool or consuming more tokens. The generic spans replace PydanticAI’s global auto-instrumentation.

Harnesses return usage in `HarnessResult`. Workers can also send `usage.updated` deltas with the existing execution ID and event sequence. Update core before workers. Core ignores retransmissions, excludes restored responses, and reconciles the deltas with the final total. Core publishes `tanuki.bot.requests`, `tanuki.bot.tokens` and, when supplied, `tanuki.bot.cost` when the attempt exits, including partial usage on failure. These numbers depend on provider reports. Native activity outside Tanuki and unreported consumption are invisible to core. Keep billing reconciliation and budget enforcement separate from telemetry.
