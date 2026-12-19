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

Core serializes callbacks in the original turn workflow. Retry an interrupted event submission with the same sequence and payload. Steering and MCP calls are deduplicated for that assignment, and the latest 256 completion acknowledgements survive worker disconnects while core stays up. A completed checkpoint can restore the transcript and participants after a core restart. An interrupted dispatch with an unknown outcome requires reconciliation. The single core replica owns live leases. Remote execution rejects unsupported spending limits and withholds tools requiring approval.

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
