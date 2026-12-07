# Tanuki

Write no comments or docstrings anywhere, including migrations, templates and config files. Add tests only when asked.

## Python

- Keep everything async: routes, dependencies, database sessions, model runs and migrations. Never block the event loop; use an async client or library, not a sync one wrapped in a thread.
- Use full words for names and keyword arguments for every call except `self`. Separate validation, setup, work and error handling with blank lines.
- Exceptions live in `tanuki/errors`, one module per feature, and subclass `TanukiError`. Errors that reach HTTP clients subclass `HttpError` and override `status_code` and `detail`; `tanuki/routers/errors.py` has the only handler.
- Events live in `tanuki/schema/events`, one module per source; `Event` in `base.py` is the discriminated union of them all.
- Parse data that crosses a process boundary (HTTP, WebSocket, model output, environment) into Pydantic models in `tanuki/schema`. Never use raw dicts or Any, everything must be typed.
- Name schemas `<Resource><Role>`: `Create` for creation input, `Update` for full updates, `Patch` for partial updates, `Detail` for one resource out, `ListItem` for list entries, as in `BotCreate` and `BotDetail`.

## Layers

- Every SQLAlchemy statement lives in a function in `tanuki/queries`. Queries take the session as `db`, hold no business logic, and call only SQLAlchemy or other queries. Name them `get_` (raises when missing), `list_`, `exists_`, `create_`, `update_` or `delete_`.
- Services in `tanuki/services` hold business logic and call queries. They never build statements or import other services.
- Services are classes with constructor-injected dependencies. They inherit the Protocols in `tanuki/proto` they implement, whose methods are `@abstractmethod`. Name a Protocol for the capability its consumer needs, not for the service behind it, and inject other services as Protocols.
- Routers get services through `Depends`, annotated with the Protocol. A router may call a query directly for simple logic.
- Only entry points commit, once, at the end: routers, tools, `tanuki/sync.py` and the worker in `tanuki/worker.py`, which commits once per claim and once per delivery. Never run background loops in the API process; use the worker or a job. Queries flush after writing.
- Tools in `tanuki/tools` are the harness's endpoints. They subclass `Tool`, get the session and services through the constructor, and every public async method is a tool the model sees. Describe each with `@describe`; it takes at most one schema plus an optional `ToolContext` and returns a schema. `tanuki/tools/toolbox.py` is the only translation to the harness, and `tanuki/lib/builtins.py` decides which tools each bot gets on each channel.

## Health probes

- `/livez` checks nothing but the process. `/readyz` checks only infrastructure the service owns, never AgentCore or model providers. `/startupz` also checks that the database schema matches the migration heads.

## Database

- Models live in `tanuki/models` and subclass `TanukiBase`.
- Relationships declare `lazy="raise"`. Queries load what the caller reads with explicit loader options.
- After changing models, generate a migration with `make migration message="<change>"` and review it. Never edit a migration that has reached `main`; add a new one.

## Bots

- Bots are rows in the `bots` table. Tanuki creates, updates and deletes each bot's AgentCore harness through the control API; never define harnesses in files or CDK. Built-in bots live in `tanuki/lib/builtins.py`, with prompts in `tanuki/prompts`, and `tanuki/sync.py` syncs them on every deploy. A pending bot's harness status is refreshed when the bot is read.
- Tanuki composes a bot's system prompt from its soul on every turn and passes it with the bot's tools and `allowedTools` as overrides; the harness itself holds only the model and memory. A bot's `config` column is parsed by `BotConfig`, and its `builtin_tools` are the only built-in harness tools the bot gets. Personal preferences live in AgentCore Memory under each person's actor id; never store them in Tanuki.
- `infra/` holds only shared AWS resources: the harness execution role and Tanuki's IAM policy.

## Dependencies

- Add dependencies with `uv add`. Never edit `uv.lock` by hand or bypass `exclude-newer`.

## Verification

Before finishing, run `make check`.
