# Tanuki

Write no comments or doc comments anywhere, including migrations, templates and config files. Add tests only when asked.

Keep the root README.md focused on the GitHub landing page. Put technical setup, configuration and implementation details in the relevant crate or plugin README.

## Principles

Judge every change against these four.

1. **Everything runs on events and hooks.** What happened is an event, and whoever cares declares a hook. A module that needs an answer now calls a small trait instead. Core holds what belongs together: the event log, turns, access, connections and delivery.
2. **Core knows no plugin.** No module, prompt, tool description or chart template in Core names one, and neither does the worker. Anyone can write a plugin of any kind in their own repository. When a plugin needs something new from Core, add a declared property, a role or an event that any plugin could use.
3. **Recover, or tell the person where they asked.** Work survives a crash, a deploy and an outage. When it finally fails or has to wait, a notice reaches the conversation it came from. A log line or a dashboard entry isn't enough.
4. **An agent can build a plugin from the docs, and a person enjoys reading the code.** A plugin needs only the `tanuki` crate, the [plugin guide](plugins/README.md) and one example to copy. If you had to read Core's internals to build one, fix the guide or the API in the same change.

## Architecture

Tanuki turns messages, schedules and changes in connected services into durable workflows. A deployment chooses which capabilities to enable and where its bots can run. It is one Cargo workspace.

- **`crates/tanuki`** is everything a plugin is built from: events, hooks, roles, tools, turns, dependency injection and the shared schemas, models and queries. Plugins depend on it and never on Core.
- **`crates/core`** is the application. It records events, matches subscriptions and coordinates workflows. It owns bot configuration, session history, steering, permissions, approvals, telemetry and delivery.
- **`crates/provider`** is what a model provider is built from. A provider connects the worker's agent loop to a service that hosts models, says which models it offers and what they cost, and never runs in Core.
- **`crates/worker`** runs workers. A worker claims a turn that fits its models and runs the agent loop on Rig, the only harness. It calls authorized tools through Core over MCP and reports progress, usage, session state and the result. It runs no command for a bot, and names no model provider.
- **`crates/computer`** is the program inside a bot's computer. It runs commands, serves files and keeps the bot's browser. Core connects to it, never the other way round, and everything it answers is untrusted.
- **`crates/protocol`** defines the messages between Core, workers and computers, and which web addresses count as public. It has no application logic or storage dependencies. Core and the worker never depend on each other.
- **`crates/macros`** holds the attributes that `crates/tanuki` re-exports. Never depend on it directly.
- **`crates/server`** holds the default binaries, `tanuki` and `tanuki-worker`, with one Cargo feature per plugin. A deployment that adds its own plugins writes its own `main`.
- **`crates/testing`** runs Tanuki against a throwaway database.
- **`plugins/<category>/<name>`** is one crate per plugin, holding its Rust, prompts, skills, migrations and dashboard pages. A program that belongs to one plugin lives in its folder, as `tanuki-acp` does in `agent_access`.

Workers already run on other machines. Core and its plugins share one process and one PostgreSQL transaction, which is what makes a change and its events commit together. Four things assume that single process: DBOS uses one executor name, the list of connected workers lives in memory, plugins receive the database session, and Core asks plugins questions directly, as `compose_turn`, `initiator` and `reads_answer` do. Don't add a fifth. Keep shared state in the database, and let plugins affect each other only through events.

Core checkpoints work as it runs. Each message a bot sends and each completed turn is another event, so replies and follow-up work use the same delivery and recovery rules as other workflows.

## Repository skills

- [Discover capabilities](.agents/skills/tanuki-capabilities/SKILL.md) to check what a deployment or a particular bot can do.
- [Build a plugin](.agents/skills/tanuki-plugins/SKILL.md) to add or extend an integration, tool or provider.
- [Trace a workflow](.agents/skills/tanuki-workflows/SKILL.md) to design triggers or schedules, follow bot turns and delivery, or investigate retries.
- [Deploy Tanuki](.agents/skills/tanuki-deploy/SKILL.md) to plan, configure or verify an installation or upgrade on a chosen host.

Skill paths are relative to the repository root.

## Rust

- Never block the runtime. Use an async client, and `spawn_blocking` only for work that is CPU-bound or has no async library, such as rendering an avatar.
- Reach for a popular, maintained crate before writing something general. Write our own only where none fits, and keep it small.
- Use full words for names. Separate validation, setup, work and error handling with blank lines. Prefer an early return to nesting, and a descriptive function to a long one.
- Import what you use at the top and call it by its short name. Import a `queries` module, not its functions: `queries::create_message(...)`.
- Errors are enums deriving `thiserror::Error` and `Failure` in the module of the feature, or a plugin's `errors.rs`. `#[failure(status = NOT_FOUND)]` makes one reach HTTP clients, `permanent` stops retries and `unwritten` promises that the outside service did nothing. `name = "..."` keeps a name that is stored or sent stable. Return `tanuki::Result`; never `unwrap` outside tests, and use `expect` only for what the source code itself guarantees.
- Parse data that crosses a process boundary (HTTP, WebSocket, model output, environment) into a type marked `#[schema]`. It derives serde, JSON Schema, OpenAPI and `garde` validation, and rejects unknown fields. Constrain a string with `text!`, as in `text!(pub BotName(1..=32) matching r"^[a-z]+$")`, and a number or list with `#[garde(...)]`. Use `serde_json::Value` only for data that really has no shape.
- Name schemas `<Resource><Role>`: `Create` for creation input, `Update` for full updates, `Patch` for partial updates, `Detail` for one resource out, `ListItem` for list entries, as in `BotCreate` and `BotDetail`.
- Make a wrong state impossible to write before checking for it at runtime: an enum over flags, a newtype over a bare string that means something, an exhaustive `match` over a wildcard.
- `unsafe` is forbidden. Clippy warnings are errors. Don't silence one without a reason a reader can see.

## Layers

- In `crates/core/src`, `engine` runs hooks for events, `turns` holds what a bot turn needs, `policy` decides what a bot may do and `mcp` serves and calls tools. `routers`, `services`, `queries`, `hooks` and `tools` hold one file per feature.
- Every SQL statement lives in a function in a `queries` module and is checked at compile time with `query!` or `query_as!`. Queries take `db: &Db` first, hold no business logic, and call only SQLx or other queries. Name them `get_` (fails when missing), `find_` (returns `None` when missing), `list_`, `exists_`, `count_`, `create_`, `update_` or `delete_`.
- Services hold business logic and call queries. A service is a struct deriving `Service` whose fields are its dependencies. Never build SQL in one.
- Dependencies are fields or parameters: `Db`, `EventSink`, `Scope`, or `Dep<T>` for a service, a resource or a trait. Hooks, routes and services all receive them the same way. Never construct a service inside a consumer. `#[service(dyn Trait)]` also offers a service as a trait, and `#[provider]` marks a function that builds something with more than its fields. Core checks the whole graph at startup and refuses a missing or circular dependency.
- Add a trait only when it hides something: the contract between Core and plugins, a narrower role of a larger service, or several implementations. Name it for the capability its consumer needs. The traits that Core offers to plugins are in `crates/tanuki/src/services.rs`.
- One `Db` belongs to one request, hook or turn, and every clone shares its transaction. Routes commit once at the end with `db.commit()`. `engine/execution.rs` owns workflow transactions: an ordinary hook commits in one step together with its events. A hook declared `checkpointed` commits as it goes through `context.checkpoints()`, resumes from its last checkpoint and may return `HookWaiting` to sleep until `EventLog::resume` names its topic. Turns use it to checkpoint harness progress, worker results, tool effects and steering decisions. The session transcript, completed event and pending hook cleanup commit together. Hooks, tools and services never commit.

## Events

- Everything that happens is an `#[event("<source>.<noun>.<past participle>")]` struct appended to the event log, which matches its hooks and enqueues one DBOS workflow per match in the same transaction. `crates/core/src/engine/execution.rs` runs that workflow and retries the hook after 10 seconds, a minute and five minutes. DBOS only executes; the event log stays the record of what happened. Core runs as one replica, replaced with `Recreate`, and DBOS resumes interrupted workflows when it starts again. The engine knows events and hooks only: give a hook or an event a declared property rather than naming one there. Never start other background loops in Core; react to an event or a `Schedule`, a cron expression with seconds, instead.
- The source in an event's name is the plugin that owns it, as in `bot.turn.completed`. `is(BotEvent)` makes an event act for a bot, so a paused bot's external writes stop. Other traits in `crates/tanuki/src/events/facets.rs` say what else an event is, and a hook can take any of them, as in `On<dyn ReplyReaction>`. Give an event a key with `.keyed(...)` when a retry could emit it twice. Never rename a stored field or event; use `upgrade` to read an old payload.
- Change Tanuki's own rows in place and emit a past-tense event in the same transaction, so anything can react. Work that calls an outside service or takes a while is instead a `<noun>.requested` event: a tool or route emits it and returns at once, and exactly one hook does the work and emits the outcome, which reaches whoever asked where they asked. The exception is an integration tool whose result the model needs within the same turn, such as the ID of an issue it just created: it calls the service directly and emits the past-tense event.
- Declare a hook as an `#[hook]` method in a `#[hooks]` block, on a plugin or on an owner in `crates/core/src/hooks`. It takes `On<Event>` and then its dependencies. `when = ...` narrows it, and `accepts = ...` does so with a method that can read the owner. Hooks with the same `partition` key run one at a time, in order, as a conversation's turns do. A hook's name is its method's name. Keep a stored name with `name = "..."` when renaming the method, and list the old owner in `previous_names(...)` when moving a hook to another plugin.
- Make outside calls idempotent or declare the hook `external_write`, which reserves the operation before it runs. Such a hook runs once unless its error is `unwritten`. Core then releases the reservation and retries, unless the error is also `permanent`. Return any other error when a request may have arrived, as after a timeout or a dropped connection. `WriteError::check` in `crates/tanuki/src/failures.rs` makes that choice for an HTTP client.
- Emit follow-ups through `EventSink::emit`, or `emit_after` to run them later, so they commit with the hook and carry its causation, correlation and trace. Return an error to retry; on `context.final_attempt`, report the failure as an event instead. A hook that succeeds after failing emits `HookRecovered`. Every hook that gives up emits `HookFailed`; to clean up after one, declare a hook on that event, as `turns.report_failed_turn` does.
- `crates/core/src/hooks/notices.rs` turns every failure, pause and approval into a `bot.notice.requested`, addressed by `Notices` to the conversation that asked. It follows `causation_id` back to the turn. An automation's notices go to `Subscription.home`, the conversation it was created in, which survives edits. A workflow step that can't run emits `StepBlocked` with a `BlockReason`; never return early without it. Set `silent_failure` on a hook only when nobody would miss its work or another event reports the failure. Notices may repeat, so `post_notice` isn't an `external_write` and still reaches people while a bot is paused.
- Bots react to `Conversational` events through subscriptions, hooks declared in data that start a turn. Plugins never start turns themselves. A turn requested while another runs in the same conversation steers it, whoever sent it, when the request has the same subscription settings and no more hops: the running turn takes the message before its next model request and the later request is skipped as answered. A message that arrives after `send_message` was called with `end_turn`, or while the turn finishes, waits for its own turn. One that arrives after any other message steers the turn. A `TurnInput` that isn't `steerable`, such as a Slack message with files, waits for its own turn, and so does every request after it. Everyone who steered a turn is in `ToolContext::participants`, and a tool that checks who is asking checks every participant. Each message carries the `speaker_user_id` of the moment it was sent, which is unset once someone else has steered, so a reply can't pass the starter's identity to the next bot.

## Plugins

- The consuming project owns the binary, model selection, plugin registration and deployment infrastructure. Core reaches plugins only through `Plugin` and the role traits in `crates/tanuki/src/plugin`.
- `#[plugin("name", roles(...))]` registers a plugin under its name, so `TANUKI_PLUGINS=memory,slack` can enable it once the binary links its crate. A plugin that needs configuration in code is built there and passed to `Tanuki::plugin`.
- A plugin's crate lives entirely in `plugins/<category>/<name>`: its models, queries, schema, events, errors, services, prompts, routes, tools and migrations. Its tables start with its name and never hold a foreign key to another plugin's or Core's tables.
- `crates/tanuki` is the API for plugins everywhere, bundled or not, and `crates/provider` the one for model providers. Treat a removal or rename there as a breaking change.
- A model provider implements `Provider`, names itself with `provider!` and depends on `tanuki-provider` only. Everything about one vendor belongs in its crate, such as its SDK, request fields, prices and old session formats.
- Combine roles as needed. `PluginRegistry::new` checks which combinations are allowed. Declare tools that bots can switch on in `bot_tools`.
- A capability a bot uses through tools is a plugin. Its `turn` returns a `PluginTurn` with tools, instructions and skills. `on_finish` receives the messages of a finished turn, and `on_release` always runs.
- A service bots act in under their own identity, such as GitHub, Sentry or Google Drive, is an `Integration`. Admins store its credentials as named connections, one per level of access, and assign a bot at most one per plugin; the plugin declares the `Credential`, `Settings` and `BotSettings` types, and its `integrate` replaces `turn`, runs only for connected bots and receives the connection unsealed. Keep connection credentials in Core. Never send them to workers, computers or chat. A model provider with `Accounts` signs in on the worker, where its login stays in a folder of its own for each bot. Core only passes on the link and the one-time code, and never holds the login. A bot's login never answers another bot.
- A plugin opens clients and caches in `start` and supplies them with `starting.supply`, so hooks, routes and services take them as `Dep<T>`. Close them with `starting.on_stop`. Never keep an optional started field on a plugin.
- A bot speaks only through Core's `send_message`, in `crates/core/src/tools/message.rs`, and every message is a `bot.message.requested`. The rest of what it writes in a conversation is private. A bot that was addressed ends its turn with `end_turn`, on its last message or alone to stay quiet. Core reminds it once when it does neither, and then puts a `notice` on the completed turn, which `notices.report_missing_answer` posts. Without a `channel`, Core resolves the destination from the turn's stored `origin_event_id`, never from the model or a plugin. Tasks, checks, teammate answers, workflow steps and isolated turns don't get the tool and return their final text instead, and neither does a turn whose text another step reads, which its plugin says with `reads_answer`. Never add a tool that posts to a chat service.
- A plugin that answers where an event came from is a `ReplyChannel`. It names its `Origin` event and returns its `Replies`; the role declares the hooks. Never write a hook that posts a turn's reply. When a message finally fails, Core emits `bot.reply.failed` and posts a notice. Subscriptions with `delivery: origin` are refused for any other plugin.
- A plugin whose bots can write elsewhere takes the role `Channels`, for bots and workflows alike. It declares what its channels take with `Posting`, reads an address in `open_channel` and posts in `post`. Answering with text needs no grant. Writing elsewhere needs the plugin's permission and the requirements that `open_channel` returns, checked on every call, and files need the file permission everywhere. `list_channels` is a convenience, so never rely on it for access.
- Plugins never check for each other by name. Declare what one offers as an event trait such as `TimedTrigger`, or a property such as `starts_workflows` or `TurnSource::internal`, and ask the registry for that. When a plugin needs work that another may offer, it declares the `<noun>.requested` event, emits it and checks `registry.handled` to learn whether anyone does that work. The plugin that does it lists the event in `Plugin::handles` and declares its hook. One plugin handles each request. Depending on another plugin's crate is allowed when one can't work without the other: `maintenance` handles the reviews that `workflows` and `schedules` request and depends on both, and neither depends on it.
- Ingress goes through `POST /events/<plugin>` to the plugin's `EventSource::receive`, which only verifies and parses. Other routes go under `/plugins/<name>`.

## Tools

- Prefer official MCP tools when they meet the integration's identity, scope and delivery requirements. Declare the allowed tools in `Plugin::permissions`. Reuse a local tool's `permissions()` and declare upstream tools by exact prefixed name. Core aggregates these declarations for the dashboard. Plugin tools start denied and Core's own start allowed. A suggested default never grants access. Core checks the bot owner's grant, connection version and resource rules on each call and after approval. Run third-party tools on external MCP servers with scoped credentials. Plugin crates are trusted application code. Keep connection credentials and resource checks in Core. Mark tools that read or write files on the bot's computer `requires_workspace` and use `context.files()`, which wakes it.
- Tools are the endpoints bots call. Each is a method marked `#[tool("description", ...)]` in a `#[tools("plugin")]` block; it takes at most one schema plus an optional `&ToolContext` and returns a schema.
- Tools default to `external_write = true`. Use `context.operation_id` where a provider accepts a client ID. Mark a tool that changes nothing at all `read_only`, on the block or the method, so [tasks handed to copies](crates/core/README.md#delegated-work) can use it. Mark a purely transactional tool with `external_write = false`. Its database changes and result then commit together.
- `crates/core/src/mcp/toolbox.rs` binds tools and checks participant access. Workers reach bound tools through an execution-scoped MCP endpoint. Core checks access on every invocation. Mark a tool that hands out power `confirm`, so each call waits until someone who took part in the turn, or an owner, confirms it. A tool that can run many others names the real one with `resolves`, and Core checks, shows and records that one; allowing the general tool opens nothing. A tool with a `grant` reaches only the built-in bots that `crates/core/src/builtins.rs` gives it, as bot building reaches only `geppetto`.

## Security

Core faces the internet, and bots read text that anyone may have written.

- Every route takes the caller as a parameter (`CurrentUser`, `AdminUser`, `UsableBot`, `OwnedBot`, a worker's credential or a verified signature). One that is open to everyone returns nothing worth reading. Answer the same for a thing that is hidden and one that doesn't exist.
- Bound whatever a caller controls: body size, time, rows, connections, memory and money. Hold no database connection while a caller sends its body; `Json<T>` in `tanuki::http` sees to that.
- A model's request carries no authority of its own. Check the people behind the turn, and fail closed when there are none.
- Decide who sees a conversation when it is read. A channel can turn private after a message was stored.
- Send credentials only to the address they belong to, and only over HTTPS or loopback. Check an address that someone else chose with `protocol::is_public_page`, or `is_public_address` once it is resolved, and check redirects too.
- A bot's commands run only on its computer. The pod is the boundary: a VM or sandbox where the cluster has one, no service account token, no cloud credentials, and a network policy that the computer checks before it runs anything. Never downgrade isolation silently, and never put a Tanuki token on a computer.
- Core treats a computer like a stranger: pin its certificate, bound the size and time of each answer, and parse nothing it sends without a schema.
- `make audit` checks dependencies. Pin actions to a commit and downloads to a checksum.

## Health probes

- `/livez` checks nothing but the process. `/readyz` checks only infrastructure the service owns, never model providers. `/startupz` also checks that the database has every migration.

## Database

- Core's migrations are in `crates/core/migrations` and a plugin's in its own `migrations` folder. Each keeps its own history table. Write the next numbered `.sql` file by hand. Never edit a migration that has reached `main`; add a new one.
- `make database` creates the development database that `query!` checks against. Run `make prepare` after changing a query, and commit the `.sqlx` folder it updates.
- Models are plain structs in `models`. Enums stored by their uppercase name use `stored_by_name!`. Use `Json<T>` for a JSON column with a known shape.

## Bots

- A bot hands work to copies of itself or to members of a team it leads, through `TaskService`. `TeamService` manages teams: a leader is an ordinary bot, a team decides who can work together and never grants access, and the leader's task limits cover the work. The batch belongs to the bot that asked, whose control row is the lock, and `turn.bot_id` is the one that works. A teammate's turn runs under `ToolLimit::Teammate`, which checks every participant's access at each tool call. Its conversation key starts with the leader's conversation, so a narrowed conversation narrows it too. A question from `ask_teammate` is a batch of its own whose `parent_task_id` names the task that waits; its `bot_id` is still the leader's, so the leader's limits and lock cover it. `TeamThreadService` puts a team's thread together from tasks, turns and `TeamMessageReceived` events when someone reads it. Whoever wrote in it takes part in every later turn of that conversation, which `TaskService::participants` sees to.
- Bots are rows in the `bots` table. `BotMessageService` handles the message API. Each turn, `BotTurnService` prepares a `HarnessTurn` and dispatches it through the selected `Runtime`. Built-in bots live in `crates/core/src/builtins.rs`, with prompts in `crates/core/prompts`, and are synced on `tanuki.started`, which each deploy emits once.
- Tanuki composes a bot's system prompt from its soul on every turn. Workers tell Core which models they offer. Core stores the lists in `offered_models`, and `Models` builds the `ModelCatalog` from them whenever someone asks, so never keep a catalogue. `ModelsChanged` says when a list changed. A bot's `model_id` selects `<runtime>:<model>`. Use separate runtime names for independently selectable workers. Its `BotConfig` sets the permitted built-in tools and minimum isolation. Start a new session when changing runtimes.
- Each bot has one computer, a pod with a disk that all its conversations share, from the plugin with the role `Computers`. `plugins/infrastructure/computers` is that plugin, and its `Host` trait is the seam for another place to run them. A bot wakes its computer with its first command. The `computers` table says what each one is doing, and events and a schedule move it along. A turn holds a use while it runs, and a computer with a use or a background command never makes room for another.
- A bot session in `bot_sessions` holds the context the model sees, which compaction may rewrite. The `memory` plugin keeps the raw transcript in `memory_messages`, never extracted or summarized, and bots search it with `search_memory` and `read_conversation`; drop or replace the plugin to change how bots remember. A turn that works on a team's task carries `team_id`, and members search what the team was asked and answered with `search_team_memory`. A session belongs to a conversation. Core stores the runtime's name and its `session_format` alongside the opaque session state, and starts over when the format changed. A conversational event's `memory_actor_id` sets visibility: public conversations use `PUBLIC_MEMORY_ACTOR` and are searchable everywhere, while DMs, private channels and the API use `private_memory_actor`, which sees public sessions plus its own and is never seen from public conversations. Keep one actor per session. Core records a conversation that turned private in `narrowed_conversations` for good, so call `Visibility::settle_actor` before storing anything by visibility.
- A bot's `avatar` names preset SVG parts in `crates/tanuki/avatars`. Never store rendered images; rasterize the parts when a PNG is needed, as for Slack app icons and previews.
- Put skills for every bot in `crates/core/skills/<name>/` or supply them at deployment with `Tanuki::skills`. Pin upstream skills to a commit and include their license. Keep integration guidance in the plugin's `skills/<name>/` and return the folder from `Plugin::skills`. Core bundles each bot's own skills from `bot_skills` with the assignment. The worker puts the bundle on the computer for the turn. Shared skills take precedence over bot-specific skills.

## Dependencies

- Declare every dependency once in the root `Cargo.toml` and use it with `.workspace = true`. Turn on only the features in use. Keep cloud dependencies in the plugin or the worker feature that needs them. Never edit `Cargo.lock` by hand.

## Verification

Before finishing, run `make check`. Tests create their own databases on the server that `TANUKI_TEST_DATABASE_URL` names; use a disposable one.
