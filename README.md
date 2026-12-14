# Tanuki

Tanuki is a Python framework for building AI bots that react to events, run on schedules and resume interrupted workflows. Your application chooses the models, tools and integrations.

## Setup

Install a [built wheel](#development) in your Python 3.15+ project with `uv add /path/to/dist/tanuki-*.whl`. Set `TANUKI_DATABASE_URL` to a PostgreSQL URL using `postgresql+asyncpg`, supply a persistent random `TANUKI_SECRET_KEY` and run `uv run tanuki-migrate`.

```python
from tanuki import ModelPlugin, Tanuki
from tanuki.plugins.dashboard.plugin import DashboardPlugin


def create_app(provider: ModelPlugin) -> Tanuki:
    app = Tanuki()
    app.register(plugin=provider)
    app.register(plugin=DashboardPlugin())
    return app
```

Pass your [model provider](tanuki/lib/plugin.py) to `create_app`. Register an identity plugin for sign-in. Call `app.run()` to start the server or `app.api()` to get the FastAPI application.

## Extending Tanuki

Clone this repository alongside your app and point your coding agent at [AGENTS.md](AGENTS.md). The [repository skills](.agents/skills) guide it through the source and [existing plugins](tanuki/plugins) to build your extension.

## Deploy

Build your application's image and run one worker. Stop the previous worker before applying migrations. For Kubernetes, use the [Helm chart](charts/tanuki) with your image and [settings](charts/tanuki/values.yaml).

## Development

Install uv, Node.js 24, Docker and Helm. Run `make setup`, then `make db` and `make migrate` for local PostgreSQL. Use `make check` to verify changes and `make build` to package Tanuki with the [dashboard](tanuki/plugins/dashboard/README.md).
