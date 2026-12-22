# Tanuki

Write no comments or docstrings anywhere, including migrations, templates and config files. Add tests only when asked.

Keep the root README.md focused on the GitHub landing page. Put technical setup, configuration and implementation details in the relevant plugin or package README.

## Principles

Judge every change against these four.

1. **Everything runs on events and hooks.** What happened is an event, and whoever cares declares a hook. A module that needs an answer now calls a small typed Protocol instead. Core holds what belongs together: the event log, turns, access, connections and delivery.
2. **Core knows no plugin.** No module, prompt, tool description or chart template in Core names one. When a plugin needs something new from Core, add a declared property, a role or an event that any plugin could use.
3. **Recover, or tell the person where they asked.** Work survives a crash, a deploy and an outage. When it finally fails or has to wait, a notice reaches the conversation it came from. A log line or a dashboard entry isn't enough.
4. **An agent can build a plugin from the docs, and a person enjoys reading the code.** A plugin needs only `tanuki.plugin`, the [plugin guide](packages/core/tanuki/plugins/README.md) and one example to copy. If you had to read Core's internals to build one, fix the guide or the API in the same change.

## Architecture

Tanuki turns messages, schedules and changes in connected services into durable workflows. A deployment chooses which capabilities to enable and where its bots can run. The workspace contains three independently installable packages.

- **Core** records events, matches subscriptions and coordinates workflows. It owns bot configuration, session history, steering, permissions, approvals, telemetry and delivery. Plugins connect external services and contribute events, tools and skills.
- **Runtime** runs workers. A worker claims a turn that fits its models and isolation policy, prepares the workspace and runs the agent loop. It calls authorized tools through Core over MCP and reports progress, usage, session state and the result.
- **Protocol** defines the shared messages for registration, assignments, isolation, progress and results. Core and Runtime depend on Protocol and never import each other. Protocol has no application logic or storage dependencies.

Workers already run on other machines. Core and its plugins share one process and one PostgreSQL transaction, which is what makes a change and its events commit together. Four things assume that single process: DBOS uses one executor name, the list of connected workers lives in memory, plugins receive the database session, and Core asks plugins questions directly, as `compose_turn` and `initiator` do. Don't add a fifth. Keep shared state in the database, and let plugins affect each other only through events.

Core checkpoints work as it runs. A completed turn becomes another event, so replies and follow-up work use the same delivery and recovery rules as other workflows.

## Repository skills

- [Discover capabilities](.agents/skills/tanuki-capabilities/SKILL.md) to check what a deployment or a particular bot can do.
- [Build a plugin](.agents/skills/tanuki-plugins/SKILL.md) to add or extend an integration, tool or provider.
- [Trace a workflow](.agents/skills/tanuki-workflows/SKILL.md) to design triggers or schedules, follow bot turns and delivery, or investigate retries.
- [Deploy Tanuki](.agents/skills/tanuki-deploy/SKILL.md) to plan, configure or verify an installation or upgrade on a chosen host.

Skill paths are relative to the repository root.

## Python

- Keep everything async: routes, dependencies, database sessions, model runs and migrations. Never block the event loop; use an async client or library, not a sync one wrapped in a thread. Runtime's Bedrock model runs boto3 in worker threads. Core uses DBOS, whose system database client runs in worker threads and whose `DBOS.launch()` blocks once at startup.
- Use full words for names and keyword arguments for every call except `self`. Separate validation, setup, work and error handling with blank lines.
- Core's exceptions live in `packages/core/tanuki/errors`, one module per feature, and a plugin's in its own `errors.py`. All subclass `TanukiError`. Errors that reach HTTP clients subclass `HttpError` and override `status_code` and `detail`; `packages/core/tanuki/routers/errors.py` has the only handler.
- Parse data that crosses a process boundary (HTTP, WebSocket, model output, environment) into Pydantic models in `packages/core/tanuki/schema` or the plugin's `schema.py`. Never use raw dicts.
- Type everything as strictly as possible and avoid `Any` where a stricter type exists. Where none does, such as a library hook that returns any tool's result, use `Any` instead of `object`.
- Name schemas `<Resource><Role>`: `Create` for creation input, `Update` for full updates, `Patch` for partial updates, `Detail` for one resource out, `ListItem` for list entries, as in `BotCreate` and `BotDetail`.

## Layers

- `packages/core/tanuki/lib/engine` runs hooks for events, `lib/turns` holds what a bot turn needs, `lib/policy` decides what a bot may do and `lib/mcp` serves and calls tools. `packages/core/tanuki/plugin` holds the plugin roles and registry. Put a module in the group that uses it, and leave only shared infrastructure at the top of `lib`.
- Every SQLAlchemy statement lives in a function in `packages/core/tanuki/queries`. Queries take the session as `db`, hold no business logic, and call only SQLAlchemy or other queries. Name them `get_` (raises when missing), `find_` (returns `None` when missing), `list_`, `exists_`, `create_`, `update_` or `delete_`.
- Services hold business logic and call queries. Keep one class per flat file in `packages/core/tanuki/services`. Never build SQL statements in a service.
- Services and tools receive dependencies through their constructors. Never construct or look up a service inside a consumer. Inside a plugin, type the parameter with the service class. Between Core and plugins, or between two Core services, use a Protocol. Keep the dependency graph acyclic. Inject infrastructure and external clients by their concrete types.
- Add a Protocol only when it hides something: the contract between Core and plugins, a narrower role of a larger service such as reading without writing, several implementations or an import cycle. A Protocol that copies one class adds a file to read and nothing else. Name each Protocol for the capability its consumer needs. Declare `@abstractmethod` methods in `packages/core/tanuki/proto.py` or the plugin's own `proto.py`. Implementations inherit their Protocols and mark methods with `@override`.
- Wire application resources in `Tanuki`, core services in `packages/core/tanuki/lib/dependencies.py` and plugin services in the plugin. Declare each service dependency as `Annotated[Capability, Depends(get_capability)]` and reuse its `Dep` alias in providers, routers and hooks. Use `app.dependency_overrides` to replace a provider across requests and workflows. A router may call a query directly for simple logic.
- Hooks take `event` and `context` first, followed by their injected dependencies. Use only providers that work without an HTTP request. `packages/core/tanuki/lib/engine/injection.py` reads their `Annotated[..., Depends(...)]` declarations and builds each provider once per attempt with the workflow's session and event sink. Only durable data crosses the DBOS queue.
- Routers commit once at the end. `packages/core/tanuki/lib/engine/execution.py` owns workflow transactions. Ordinary hooks commit in one DBOS transaction step. A hook declared with `checkpointed=True` commits as it goes through `context.checkpoints`, resumes from its last checkpoint and may raise `HookWaitingError` to sleep until `context.store.resume` names its topic. Turns use it to checkpoint harness progress, worker results, tool effects and steering decisions. The session transcript, completed event and pending hook cleanup commit together. Hooks, tools and services never commit. Queries flush after writing.

## Events

- Everything that happens is an `Event` appended to the event store, which matches its hooks and enqueues one DBOS workflow per match in the same transaction. `packages/core/tanuki/lib/engine/execution.py` runs that workflow inside the API process and retries the hook with backoff. DBOS only executes; the event log stays the record of what happened. Core runs as one replica, replaced with `Recreate`, and DBOS resumes interrupted workflows when it starts again. The engine in `packages/core/tanuki/lib/engine` knows events and hooks only: give a hook or an event a declared property rather than naming a hook, an event class or a plugin there. Never start other background loops in Core; react to an event or a `Schedule`, a cron expression with seconds, instead.
- A hook binds a function to an event. `packages/core/tanuki/lib/engine/hooks.py` matches every hook the same way whatever declared it: a `HookSource` yields `Hook`s, from `@hook` methods on a `Hooks` class or from subscriptions, which are hooks declared in data.
- Register core event classes in `packages/core/tanuki/schema/events/catalog.py` and plugin event classes in `Plugin.events`. Name event types `<source>.<noun>.<past participle>`, as in `bot.turn.completed`, where the source is the plugin that owns the event. Subclass `BotEvent` for anything a bot does, so a paused bot's external writes stop. Events are frozen; give an event a `key` when a retry or a second replica could emit it twice.
- Change Tanuki's own rows in place and emit a past-tense event in the same transaction, so anything can react. Work that calls an outside service or takes a while is instead a `<noun>.requested` event: a tool or route emits it and returns at once, and exactly one hook does the work and emits the outcome, which reaches whoever asked where they asked. The exception is an integration tool whose result the model needs within the same turn, such as the ID of an issue it just created: it calls the service directly and emits the past-tense event.
- Declare a hook as an `@hook(EventType, name=..., when=..., partition=...)` method on a `Hooks` class in `packages/core/tanuki/hooks` registered by `Tanuki`, or on a plugin. When a match also depends on which plugin declares the hook, pass a method as `accepts`, as `ReplyChannel` does. Never override `declarations` to generate hooks. Hooks with the same `partition` key run one at a time, in order, as a conversation's turns do. Keep the registered name stable when renaming a method, and list the old owner in `previous_names` when moving a hook to another plugin. Make outside calls idempotent or set `external_write=True` on the hook to reserve the operation before dispatch. Interrupted writes require reconciliation. A hook with `external_write=True` runs once unless it raises `UnwrittenError`, which promises that the outside service did nothing. Core then releases the reservation and retries with backoff. Also subclass `PermanentError` when retrying can't help. When a request may have arrived, as after a timeout or a dropped connection, raise anything else. `WriteFailures` in `packages/core/tanuki/lib/failures.py` makes that choice for an HTTP client. Emit follow-ups with `context.events.emit`, passing `delay=` to run them later, so they commit with the hook and carry its causation, correlation and trace. Raise to retry; on `context.final_attempt`, report the failure as an event instead. Raise a `PermanentError` when retrying can't help. A hook that succeeds after failing emits `HookRecovered`. Every hook that gives up emits `HookFailed`; to clean up after one, declare a hook on that event, as `turns.report_failed_turn` does.
- `packages/core/tanuki/hooks/notices.py` turns every failure, pause and approval into a `bot.notice.requested`, addressed by `NoticeService` to the conversation that asked. It follows `causation_id` back to the turn. An automation's notices go to `Subscription.home`, the conversation it was created in, which survives edits. A workflow step that can't run emits `StepBlocked` with a `BlockReason`; never return early without it. Set `silent_failure=True` on a hook only when nobody would miss its work or another event reports the failure. Notices may repeat, so `post_notice` isn't an `external_write` and still reaches people while a bot is paused.
- Bots react to `Conversational` events through subscriptions, data-defined hooks that start a turn. Plugins never start turns themselves. A turn requested while another runs in the same conversation steers it, whoever sent it, when the request has the same subscription settings and no more hops: the running turn takes the message before its next model request and the later request is skipped as answered. A message that arrives while the turn writes its final answer waits for its own turn, so that answer is still posted. A `TurnInput` that isn't `steerable`, such as a Slack message with files, waits for its own turn, and so does every request after it. Everyone who steered a turn is in `ToolContext.participants`, and a tool that checks who is asking checks every participant. What a turn posts carries `speaker_user_id`, which is unset once someone else has steered, so a reply can't pass the starter's identity to the next bot.

## Plugins

- The consuming project owns application entry points, model selection, plugin registration and deployment infrastructure. Core accesses plugins through `Plugin` interfaces.
- A bundled Core plugin lives entirely in `packages/core/tanuki/plugins/<category>/<name>/`: its models, queries, schema, events, errors, protos, services, prompts, router and tools. Its tables join the shared migration tree and never hold a foreign key to core tables. A plugin outside this repository declares `Plugin.tables` and keeps its own migrations.
- `packages/core/tanuki/plugin/__init__.py` is the API for plugins outside this repository. Export what they need there, and treat a removal or rename as a breaking change. `memory` and `datadog` import nothing else from Core, which the `plugin-api` lint hook checks, so the API stays in use. Other bundled plugins import from the defining modules.
- Combine roles from `packages/core/tanuki/plugin` as needed. Check `PluginRegistry.register` for constraints on combining providers. Declare tools that bots can switch on in the plugin's `bot_tools`.
- Keep cloud dependencies in optional extras of the package that uses them. Core plugins register worker pools and model IDs. Put harnesses, model clients, execution environments and bot workspaces in Runtime.
- A capability a bot uses through tools is a plugin. Its `turn` context manager yields a `PluginTurn` with tools, instructions and skill directories. It reads `PluginTurn.messages` after the yield and releases its resources on exit. Only bot building, profiles and subscriptions stay core tools.
- A service bots act in under their own identity, such as GitHub, Sentry or Google Drive, is an `IntegrationPlugin`. Admins store its credentials as named connections, one per level of access, and assign a bot at most one per plugin; the plugin declares the credential, connection-settings and bot-settings schemas, and its `integrate` replaces `turn`, runs only for connected bots and receives the connection unsealed. Keep connection credentials in Core. Never send them to workers or chat.
- A plugin opens clients and caches in `lifespan` and yields the object that owns them. Core stores it by type. Providers declare it as `Annotated[ExampleApi, Depends(resource(kind=ExampleApi))]`, which `app.dependency_overrides` can replace, and plugin methods call `self.tanuki.resources.get(kind=ExampleApi)`. Never keep an optional started attribute on a plugin or look a plugin up by its class.
- Plugins see `PluginContext`. The engine, session factory, hook registry and application stay in `TanukiContext`, which only Core uses.
- A plugin that answers where an event came from is a `ReplyChannel`. It names its origin event in `reply_origin` and yields a `ReplyProtocol` from `replies`; the role declares the outcome hooks. Never write a hook that posts a turn's reply. When a reply finally fails, Core emits `bot.reply.failed` and posts a notice. Subscriptions with `delivery: origin` are refused for any other plugin.
- Plugins never check for each other by name. Declare what one offers as an event base class such as `TimedTrigger`, or a class attribute such as `Event.starts_workflows` or `TurnSource.internal`, and ask the registry for that. When a plugin needs work that another may offer, it declares the `<noun>.requested` event, emits it and checks `registry.handled` to learn whether anyone does that work. The plugin that does it lists the event in `Plugin.handles` and declares its hook. One plugin handles each request. Importing another plugin is a dependency: `maintenance` handles the reviews that `workflows` and `schedules` request and imports both, and neither imports it.
- Ingress goes through `POST /events/<plugin>` to the plugin's `EventSource.receive`, which only verifies and parses. Other routes go under `/plugins/<name>`.

## Tools

- Prefer official MCP tools when they meet the integration's identity, scope and delivery requirements. Declare the allowed tools in `Plugin.permissions`. Reuse a local tool class's `permissions` and declare upstream tools by exact prefixed name. Core aggregates these declarations for the dashboard. Plugin tools start denied. A suggested default never grants access. Core checks the bot owner's grant, connection version and resource rules on each call and after approval. Run third-party tools on external MCP servers with scoped credentials. In-process Python extensions are trusted application code. Keep connection credentials and resource checks in Core. Mark tools that read or write the bot's workspace with `requires_workspace=True` and use `context.files`, which asks the worker that holds the turn.
- Tools in `packages/core/tanuki/tools` and in plugins are the endpoints bots call. They subclass `Tool`, get services through the constructor, and every public async method is a tool the model sees. Declare each with `@tool(description, scope=..., level=...)`; it takes at most one schema plus an optional `ToolContext` and returns a schema.
- Tools default to `external_write=True`. Use `context.operation_id` where a provider accepts a client ID. Mark a read or a purely transactional tool with `external_write=False` on the class or decorator. Its database changes and result then commit together.
- `packages/core/tanuki/tools/toolbox.py` binds tools and checks participant access. Workers access bound tools through an execution-scoped MCP endpoint. Core checks access on every invocation. A tool with a `grant` reaches only the built-in bots `packages/core/tanuki/lib/builtins.py` give that grant, as bot building reaches only `geppetto`.

## Health probes

- `/livez` checks nothing but the process. `/readyz` checks only infrastructure the service owns, never AgentCore or model providers. `/startupz` also checks that the database schema matches the migration heads.

## Database

- Models live in `packages/core/tanuki/models` or a plugin's `models.py` and subclass `TanukiBase`.
- Relationships declare `lazy="raise"`. Queries load what the caller reads with explicit loader options.
- After changing models, generate a migration with `make migration message="<change>"` and review it. Never edit a migration that has reached `main`; add a new one.

## Bots

- Bots are rows in the `bots` table. `BotMessageService` handles the message API. Each turn, `BotTurnService` prepares a `HarnessTurn` and dispatches it through the selected `RuntimePlugin`. Built-in bots live in `packages/core/tanuki/lib/builtins.py`, with prompts in `packages/core/tanuki/prompts`, and are synced on `tanuki.started`, which each deploy emits once.
- Tanuki composes a bot's system prompt from its soul on every turn. `ModelCatalog` gathers models from registered worker pools. A bot's `model_id` selects `<runtime>:<model>`. Use separate runtime names for independently selectable workers that run the same harness. Its `BotConfig` sets the permitted built-in tools and minimum isolation. Core checks placement before assignment. Runtime supplies the environment and workspace. A local directory provides no isolation. Start a new session when changing runtimes or harnesses.
- A bot session in `bot_sessions` holds the context the model sees, which compaction may rewrite. The `memory` plugin keeps the raw transcript in `memory_messages`, never extracted or summarized, and bots search it with `search_memory` and `read_conversation`; drop or replace the plugin to change how bots remember. A session belongs to a conversation. Core stores the runtime name and harness type alongside the opaque session state. A conversational event's `memory_actor_id` sets visibility: public conversations use `PUBLIC_MEMORY_ACTOR` and are searchable everywhere, while DMs, private channels and the API use `private_memory_actor`, which sees public sessions plus its own and is never seen from public conversations. Keep one actor per session.
- A bot's `avatar` names preset SVG parts in `packages/core/tanuki/avatars/`, generated by `scripts/avatars.py`; change the script and rerun it rather than editing the SVGs. Never store rendered images; rasterize the parts when a PNG is needed, as for Slack app icons and previews.
- Put skills for every bot in `packages/core/tanuki/skills/<name>/` or supply them at deployment with `Tanuki(skill_directories=...)`. Pin upstream skills to a commit and include their license. Keep integration guidance in the plugin's `skills/<name>/` and pass the parent directory through `PluginTurn.skills`. Core bundles each bot's own skills from `bot_skills` with the assignment. Runtime materializes the bundle for the turn. Shared skills take precedence over bot-specific skills.

## Dependencies

- Add dependencies with `uv add --package <distribution>`. Keep shared tooling at the workspace root and package tests beside their implementation. Never edit `uv.lock` by hand or bypass `exclude-newer`.

## Verification

Before finishing, run `make check`. If overriding the database in `scripts/check-migrations`, use a dedicated disposable database.
