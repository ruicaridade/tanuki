# Tanuki Core

Core runs the API, event processing and workflow engine in one process. Your application registers plugins, declares worker pools and starts the server. A [Runtime worker](../runtime) claims each model turn. You can also [connect an MCP client](tanuki/tools/README.md) directly to Core.

## Install

Choose a [release](https://github.com/ruicaridade/tanuki/releases) with all three packages. Install the matching Core and Protocol wheels in your Python 3.15+ application. Add the extras your [plugins](tanuki/plugins) require. Set `version` to the release number without the leading `v`.

```sh
base="https://github.com/ruicaridade/tanuki/releases/download/v${version}"
uv add --raw "tanuki-protocol @ ${base}/tanuki_protocol-${version}-py3-none-any.whl" \
  "tanuki @ ${base}/tanuki-${version}-py3-none-any.whl"
```

Commit your project manifest and lockfile together. Set `TANUKI_DATABASE_URL` to a PostgreSQL URL using `postgresql+asyncpg`, supply a persistent random `TANUKI_SECRET_KEY` and run `uv run tanuki-migrate` before starting Core. If you register a [plugin with its own tables](tanuki/plugins/README.md#writing-a-plugin-outside-this-repository), run a script that calls `app.migrate()` on your `Tanuki` instance instead.

## Run

```python
from tanuki import RuntimePlugin, Tanuki


def create_app(pool: RuntimePlugin) -> Tanuki:
    app = Tanuki(plugins=["activity", "chat", "workflows", "maintenance", "dashboard"])
    app.register(plugin=pool)
    return app
```

Use the [worker setup guide](../runtime) to configure a pool with its model list and credential. Register an identity plugin for sign-in. Call `app.run()` to start the server or `app.api()` to get the FastAPI application. You can also select bundled plugins with `TANUKI_PLUGINS`. Register [third-party MCP integrations](tanuki/plugins/README.md#third-party-mcp-integrations) separately and grant each bot the tools it needs.

Run one Core replica. Stop it before applying migrations. Deploy workers separately and keep model credentials on the workers. See the [Helm chart](../../charts/tanuki) for Kubernetes.

## Development

From the repository root, install uv, Node.js 24, Docker and Helm. Run `make setup`, then `make db` and `make migrate` for local PostgreSQL. Run `make check` for verification and `make build` to build all three packages and the [dashboard](tanuki/plugins/interfaces/dashboard).

The [contributor guide](../../AGENTS.md) and [repository skills](../../.agents/skills) describe the architecture and extension points. Each package owns its dependencies and tests. The workspace shares tooling and one lockfile.

CI builds all three packages with the same version. The patch number counts first-parent commits since the base release tag. Successful pushes to the default branch publish wheels and source distributions together.
