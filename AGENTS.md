# Tanuki

Write no comments or docstrings anywhere, including migrations, templates and config files. Add tests only when asked.

Keep the root README.md focused on the GitHub landing page. Put technical setup, configuration and implementation details in the relevant plugin or package README.

## Repository skills

- [Discover capabilities](.agents/skills/tanuki-capabilities/SKILL.md) to check what a deployment or a particular bot can do.
- [Build a plugin](.agents/skills/tanuki-plugins/SKILL.md) to add or extend an integration, tool or provider.
- [Trace a workflow](.agents/skills/tanuki-workflows/SKILL.md) to design triggers or schedules, follow bot turns and delivery, or investigate retries.
- [Deploy Tanuki](.agents/skills/tanuki-deploy/SKILL.md) to plan, configure or verify an installation or upgrade on a chosen host.

Skill paths are relative to the repository root.

## Python

- Keep everything async: routes, dependencies, database sessions, model runs and migrations. Never block the event loop; use an async client or library, not a sync one wrapped in a thread. The exceptions are PydanticAI's `BedrockConverseModel`, which runs boto3 in worker threads, and DBOS, whose system database client runs in worker threads and whose `DBOS.launch()` blocks once at startup.
- Use full words for names and keyword arguments for every call except `self`. Separate validation, setup, work and error handling with blank lines.
- Exceptions live in `tanuki/errors`, one module per feature, and subclass `TanukiError`. Errors that reach HTTP clients subclass `HttpError` and override `status_code` and `detail`; `tanuki/routers/errors.py` has the only handler.
- Parse data that crosses a process boundary (HTTP, WebSocket, model output, environment) into Pydantic models in `tanuki/schema`. Never use raw dicts or Any, everything must be typed.
- Name schemas `<Resource><Role>`: `Create` for creation input, `Update` for full updates, `Patch` for partial updates, `Detail` for one resource out, `ListItem` for list entries, as in `BotCreate` and `BotDetail`.

## Layers

- Every SQLAlchemy statement lives in a function in `tanuki/queries`. Queries take the session as `db`, hold no business logic, and call only SQLAlchemy or other queries. Name them `get_` (raises when missing), `find_` (returns `None` when missing), `list_`, `exists_`, `create_`, `update_` or `delete_`.
- Services hold business logic and call queries. Keep one class per flat file in `tanuki/services`. Never build SQL statements in a service.
- Services and tools receive dependencies through their constructors. A service may call another service only through an injected Protocol. Never import, construct or look up a service inside a consumer. Keep the dependency graph acyclic. Inject infrastructure and external clients by their concrete types.
- Name each Protocol for the capability its consumer needs. Declare `@abstractmethod` methods in `tanuki/proto.py` or the plugin's own `proto.py`. Implementations inherit their Protocols and mark methods with `@override`.
- Wire application resources in `Tanuki`, core services in `tanuki/lib/dependencies.py` and plugin services in the plugin. Declare each service dependency as `Annotated[CapabilityProtocol, Depends(get_capability)]` and reuse its `Dep` alias in providers, routers and hooks. Use `app.dependency_overrides` to replace a provider across requests and workflows. A router may call a query directly for simple logic.
- Hooks take `event` and `context` first, followed by their injected dependencies. Use only providers that work without an HTTP request. `tanuki/lib/injection.py` resolves them per attempt with the workflow's session and event sink. Keep FastAPI's internal resolver calls there. Only durable data crosses the DBOS queue.
- Routers commit once at the end. `tanuki/lib/execution.py` owns workflow transactions. Ordinary hooks commit in one DBOS transaction step. Turns checkpoint model responses, tool effects and steering decisions between steps. The session transcript, completed event and reaction cleanup commit together. Hooks, tools and services never commit. Queries flush after writing.

## Events

- Everything that happens is an `Event` appended to the event store, which matches its hooks and enqueues one DBOS workflow per match in the same transaction. `tanuki/lib/execution.py` runs that workflow inside the API process and retries the hook with backoff. DBOS only executes; the event log stays the record of what happened. Tanuki runs as one replica, replaced with `Recreate`, and DBOS resumes interrupted workflows when it starts again. Never start other background loops; react to an event or a `Schedule`, a cron expression with seconds, instead.
- A hook binds a function to an event. `tanuki/lib/hooks.py` matches every hook the same way whatever declared it: a `HookSource` yields `Hook`s, from `@hook` methods on a `Hooks` class or from subscriptions, which are hooks declared in data.
- Register core event classes in `tanuki/schema/events/catalog.py` and plugin event classes in `Plugin.events`. Name event types `<source>.<noun>.<past participle>`, as in `bot.turn.completed`. Events are frozen; give an event a `key` when a retry or a second replica could emit it twice.
- Change Tanuki's own rows in place and emit a past-tense event in the same transaction, so anything can react. Work that calls an outside service or takes a while is instead a `<noun>.requested` event: a tool or route emits it and returns at once, and exactly one hook does the work and emits the outcome, which reaches whoever asked where they asked. The exception is an integration tool whose result the model needs within the same turn, such as the ID of an issue it just created: it calls the service directly and emits the past-tense event.
- Declare a hook as an `@hook(EventType, name=..., when=..., partition=...)` method on a `Hooks` class in `tanuki/hooks` registered by `Tanuki`, or on a plugin. Hooks with the same `partition` key run one at a time, in order, as a conversation's turns do. Keep the registered name stable when renaming a method. Make outside calls idempotent or set `external_write=True` on the hook to reserve the operation before dispatch. Interrupted writes require reconciliation. Emit follow-ups with `context.events.emit`, passing `delay=` to run them later, so they commit with the hook and carry its causation, correlation and trace. Raise to retry; on `context.final_attempt`, report the failure as an event instead.
- Bots react to `Conversational` events through subscriptions, data-defined hooks that start a turn. Plugins never start turns themselves. A turn requested while another runs in the same conversation steers it, whoever sent it, when the request has the same subscription settings and no more hops: the running turn takes the message after its next step and the later request is skipped as answered. A `TurnInput` that isn't `steerable`, such as a Slack message with files, waits for its own turn, and so does every request after it. Everyone who steered a turn is in `ToolContext.participants`, and a tool that checks who is asking checks every participant. What a turn posts carries `speaker_user_id`, which is unset once someone else has steered, so a reply can't pass the starter's identity to the next bot.

## Plugins

- The consuming project owns application entry points, model selection, plugin registration and deployment infrastructure. Core accesses plugins through `Plugin` interfaces.
- A bundled plugin lives entirely in `tanuki/plugins/<category>/<name>/`: its models, queries, schema, events, errors, protos, services, prompts, router and tools. Its tables join the shared migration tree and never hold a foreign key to core tables.
- Combine roles from `tanuki/lib/plugin.py` as needed. Check `PluginRegistry.register` for constraints on combining providers. Declare tools that bots can switch on in the plugin's `bot_tools`.
- Core never depends on a cloud: Bedrock and Code Interpreter are the `bedrock` and `code_interpreter` plugins, and a plugin's third-party dependencies go in its own extra in `pyproject.toml`.
- A capability a bot uses through tools, such as Slack, the browser or memory, is a plugin. Its `turn` context manager runs around every turn and yields a `PluginTurn` with that turn's tools, a system prompt section, skill directories, the environment variables its shell commands run with, and secret ones the shell masks in their output; it releases what it opened on exit, and reads `PluginTurn.messages` after the yield to see what the turn added. Only bot building, profiles and subscriptions stay core tools.
- A service bots act in under their own identity, such as GitHub, Sentry or Google Drive, is an `IntegrationPlugin`. Admins store its credentials as named connections, one per level of access, and assign a bot at most one per plugin; the plugin declares the credential, connection-settings and bot-settings schemas, and its `integrate` replaces `turn`, runs only for connected bots and receives the connection unsealed. Long-lived credentials never reach the sandbox or chat; the shell gets only short-lived, narrowly scoped tokens.
- Ingress goes through `POST /events/<plugin>` to the plugin's `EventSource.receive`, which only verifies and parses. Other routes go under `/plugins/<name>`.

## Tools

- Tools in `tanuki/tools` and in plugins are the endpoints bots call. They subclass `Tool`, get services through the constructor, and every public async method is a tool the model sees. Declare each with `@tool(description, scope=..., level=...)`; it takes at most one schema plus an optional `ToolContext` and returns a schema.
- Tools default to `external_write=True`. Use `context.operation_id` where a provider accepts a client ID. Mark a read or a purely transactional tool with `external_write=False` on the class or decorator. Its database changes and result then commit together.
- `tanuki/tools/toolbox.py` binds tools and checks participant access. Each harness translates those tools and the MCP servers in `PluginTurn.servers` to its own API. A tool with a `grant` reaches only the built-in bots `tanuki/lib/builtins.py` give that grant, as bot building reaches only `geppetto`.

## Health probes

- `/livez` checks nothing but the process. `/readyz` checks only infrastructure the service owns, never AgentCore or model providers. `/startupz` also checks that the database schema matches the migration heads.

## Database

- Models live in `tanuki/models` or a plugin's `models.py` and subclass `TanukiBase`.
- Relationships declare `lazy="raise"`. Queries load what the caller reads with explicit loader options.
- After changing models, generate a migration with `make migration message="<change>"` and review it. Never edit a migration that has reached `main`; add a new one.

## Bots

- Bots are rows in the `bots` table. `BotMessageService` handles the message API. Each turn, `BotTurnService` prepares a `HarnessTurn` and runs the selected `HarnessPlugin`. Core owns session state, steering decisions and replay. The harness owns its agent loop and translates messages and usage into a `HarnessResult`. Built-in bots live in `tanuki/lib/builtins.py`, with prompts in `tanuki/prompts`, and are synced on `tanuki.started`, which each deploy emits once.
- Tanuki composes a bot's system prompt from its soul on every turn. `ModelCatalog` gathers models from each `ModelPlugin` and `HarnessPlugin`, and a bot's `model_id` names one as `<plugin>:<model>`. Add a Bedrock model only after checking its request fields against Bedrock. A bot's `config` column is parsed by `BotConfig`, and its `builtin_tools` pick the harness capabilities the bot gets. Shell and file tools run in the sandbox plugin's workspace or, without one, in a local folder per bot session under `workspace_dir`, which isolates nothing; the session keeps the workspace id. The `browser` plugin drives an AgentCore Browser session through Playwright for bots that list `browser` in `tools`.
- A bot session in `bot_sessions` holds the context the model sees, which compaction may rewrite. The `memory` plugin keeps the raw transcript in `memory_messages`, never extracted or summarized, and bots search it with `search_memory` and `read_conversation`; drop or replace the plugin to change how bots remember. A session is a Slack thread, a PR or an API conversation. A conversational event's `memory_actor_id` sets visibility: public conversations use `PUBLIC_MEMORY_ACTOR` and are searchable everywhere, while DMs, private channels and the API use `private_memory_actor`, which sees public sessions plus its own and is never seen from public conversations. Keep one actor per session.
- A bot's `avatar` names preset SVG parts in `tanuki/avatars/`, generated by `scripts/avatars.py`; change the script and rerun it rather than editing the SVGs. Never store rendered images; rasterize the parts when a PNG is needed, as for Slack app icons and previews.
- Put skills for every bot in `tanuki/skills/<name>/` or supply them at deployment with `Tanuki(skill_directories=...)`. Pin upstream skills to a commit and include their license. Keep integration guidance in the plugin's `skills/<name>/` and pass the parent directory through `PluginTurn.skills`. A bot's own skills live in `bot_skills` and reach its turns through an in-memory workspace. Shared skills take precedence over bot-specific skills.

## Dependencies

- Add dependencies with `uv add`. Never edit `uv.lock` by hand or bypass `exclude-newer`.

## Verification

Before finishing, run `make check`. If overriding the database in `scripts/check-migrations`, use a dedicated disposable database.
