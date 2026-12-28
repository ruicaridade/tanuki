# Tanuki

[How Tanuki is built](crates/core/README.md#architecture) says what each crate does and how a turn runs. The [plugin guide](plugins/README.md) covers everything a plugin can do, and the [feature guide](crates/features/README.md) how to build one of Tanuki's own parts.

Write no comments or doc comments anywhere, including migrations, templates and config files. Add tests only when asked.

Keep the root README.md focused on the GitHub landing page. Put technical setup, configuration and implementation details in the relevant crate or plugin README.

## Principles

Judge every change against these five.

1. **Everything runs on events and hooks.** What happened is an event, and whoever cares declares a hook. A module that needs an answer now calls a small trait instead. Core holds only the event log, turns, access, connections and delivery.
2. **Core knows no plugin.** No module, prompt, tool description or chart template in Core names one, and neither does the worker. When a plugin needs something new from Core, add a declared property, a role or an event that any plugin could use.
3. **Recover, or tell the person where they asked.** Work survives a crash, a deploy and an outage. When it finally fails or has to wait, a notice reaches the conversation it came from. A log line or a dashboard entry isn't enough.
4. **Tanuki assumes no infrastructure.** Core, its plugins, the worker and the computer's program name no platform. Only an adapter holds a platform's client or credentials, and which one is on the other end is only configuration.
5. **An agent can build a plugin from the docs, and a person enjoys reading the code.** A plugin needs only the plugin guide and one example to copy. If you had to read Core's internals to build one, fix the guide or the API in the same change.

## Boundaries

- A plugin is a program of its own with a `plugin.json`. In Rust it depends on `crates/plugin` only, and the host in `crates/host` runs it. It never gets Core's database session. It answers Core over HTTP and MCP, asks Core over `/plugin-api` with the token of the call, and keeps its tables in a schema with a login of its own. Never link a plugin into Core.
- A feature, one of Tanuki's own parts in `crates/features/<name>`, is a crate that `crates/server` always links. It follows every rule for plugins here, depends on `crates/tanuki` and never on Core, and Core neither depends on one nor names one. Model providers depend on `tanuki-provider` only, and the ones built on Rig also share `plugins/models/rig`. Nothing else uses Rig. Core and the worker never depend on each other. Never depend on `crates/macros` directly.
- `crates/plugin`, `crates/provider`, `plugin.json` and the messages in `crates/protocol/src/plugin.rs` are public APIs. Treat a removal or rename there as a breaking change. `crates/tanuki` serves only features.
- `crates/protocol` has no application logic or storage dependencies.
- Core and the features share one process and one PostgreSQL transaction. Four things assume that: DBOS uses one executor name, the list of connected workers lives in memory, plugins receive the database session, and Core asks plugins questions directly, as `compose_turn`, `initiator` and `reads_answer` do. Don't add a fifth. Keep shared state in the database, and let plugins affect each other only through events.

## Rust

- Never block the runtime. Use an async client, and `spawn_blocking` only for work that is CPU-bound or has no async library.
- Reach for a popular, maintained crate before writing something general. Write our own only where none fits, and keep it small.
- Use full words for names. Separate validation, setup, work and error handling with blank lines. Prefer an early return to nesting, and a descriptive function to a long one.
- Import what you use at the top and call it by its short name. Import a `queries` module, not its functions: `queries::create_message(...)`.
- Errors are enums deriving `thiserror::Error` and `Failure` in the module of the feature, or a plugin's `errors.rs`. `permanent` stops retries, `unwritten` promises that the outside service did nothing, and `name = "..."` keeps a stored or sent name stable. Return `tanuki::Result`; never `unwrap` outside tests, and use `expect` only for what the source code itself guarantees.
- Parse data that crosses a process boundary (HTTP, WebSocket, model output, environment) into a type marked `#[schema]`. Constrain a string with `text!` and a number or list with `#[garde(...)]`. Use `serde_json::Value` only for data that really has no shape.
- Name schemas `<Resource><Role>`: `Create` for creation input, `Update` for full updates, `Patch` for partial updates, `Detail` for one resource out, `ListItem` for list entries.
- Make a wrong state impossible to write before checking for it at runtime: an enum over flags, a newtype over a bare string that means something, an exhaustive `match` over a wildcard.
- Don't silence a Clippy warning without a reason a reader can see.
- Declare every dependency once in the root `Cargo.toml` and use it with `.workspace = true`, with only the features in use. Keep cloud dependencies in the plugin or the worker feature that needs them. Never edit `Cargo.lock` by hand.

## Layers

- Every SQL statement lives in a function in a `queries` module and is checked at compile time with `query!` or `query_as!`. Queries take `db: &Db` first, hold no business logic, and call only SQLx or other queries. Name them `get_` (fails when missing), `find_` (returns `None` when missing), `list_`, `exists_`, `count_`, `create_`, `update_` or `delete_`.
- Services hold business logic and call queries. Never build SQL in one.
- Dependencies are fields or parameters: `Db`, `EventSink`, `Scope`, or `Dep<T>`. Never construct a service inside a consumer.
- Add a trait only when it hides something: the contract between Core and plugins, a narrower role of a larger service, or several implementations. Name it for the capability its consumer needs.
- One `Db` belongs to one request, hook or turn, and every clone shares its transaction. Routes commit once at the end with `db.commit()`, and `engine/execution.rs` owns workflow transactions. Hooks, tools and services never commit. A hook that must commit as it goes is declared `checkpointed` and uses `context.checkpoints()`.

## Events

- Everything that happens is an `#[event("<source>.<noun>.<past participle>")]` struct, whose source is the plugin that owns it. `is(BotEvent)` makes an event act for a bot, so a paused bot's external writes stop. Give an event a key with `.keyed(...)` when a retry could emit it twice. Never rename a stored field or event; use `upgrade` to read an old payload.
- The engine knows events and hooks only: give a hook or an event a declared property rather than naming one there. Never start other background loops in Core; react to an event or a `Schedule`, a cron expression with seconds, instead. The one exception is `crates/core/src/hosted/listeners.rs`, which holds a request open to each plugin that `listens`. Its row in `plugin_listeners` lets only one Core listen at a time, so it doesn't assume one process.
- Change Tanuki's own rows in place and emit a past-tense event in the same transaction. Work that calls an outside service or takes a while is instead a `<noun>.requested` event: a tool or route emits it and returns at once, and exactly one hook does the work and emits the outcome, which reaches whoever asked where they asked. The exception is an integration tool whose result the model needs within the same turn: it calls the service directly and emits the past-tense event.
- A hook's name is its method's name and is stored. Keep it with `name = "..."` when renaming the method, and list the old owner in `previous_names(...)` when moving a hook to another plugin. Hooks with the same `partition` key run one at a time, in order.
- Make outside calls idempotent or declare the hook `external_write`, which runs once unless its error is `unwritten`. Return any other error when a request may have arrived, as after a timeout or a dropped connection. `WriteError::check` in `crates/tanuki/src/failures.rs` makes that choice for an HTTP client.
- Emit follow-ups through `EventSink::emit` or `emit_after`, so they commit with the hook and carry its causation. Return an error to retry; on `context.final_attempt`, report the failure as an event instead. To clean up after a hook that gave up, declare a hook on `HookFailed`.
- Failures, pauses and approvals reach people through `crates/core/src/hooks/notices.rs`. A workflow step that can't run emits `StepBlocked` with a `BlockReason`; never return early without it. Set `silent_failure` on a hook only when nobody would miss its work or another event reports the failure. Notices may repeat, so `post_notice` isn't an `external_write` and still reaches people while a bot is paused.
- Bots react to `Conversational` events through subscriptions. Plugins never start turns themselves.
- A later message can steer a running turn, whoever sent it. A tool that checks who is asking therefore checks every one of `ToolContext::participants`, and nothing may pass the starter's identity on once `speaker_user_id` is unset.

## Plugins

- A plugin's crate lives entirely in `plugins/integrations/<name>`, `plugins/models/<name>` or, for a feature, `crates/features/<name>`, with its models, queries, events, prompts, routes, tools and migrations. Its tables start with its name and never hold a foreign key to another plugin's or Core's tables. A program that belongs to one plugin lives in its folder.
- Everything about one model vendor belongs in its provider crate, such as its SDK, request fields, prices and old session formats.
- All plugins that are programs run in one container beside Core, never one each. A plugin like this enforces its own settings on every call, returns its events with the result and expects to be stopped when nobody uses it.
- A capability a bot uses through tools is a plugin. A service bots act in under their own identity is an `Integration`.
- Keep connection credentials in Core. Never send them to workers, computers or chat. A model provider with `Accounts` signs in on the worker: Core passes on the link and the one-time code and never holds the login, and a bot's login never answers another bot.
- Open clients and caches in `start`, supply them with `starting.supply` and close them with `starting.on_stop`. Never keep an optional started field on a plugin.
- A bot speaks only through Core's `send_message`. Never add a tool that posts to a chat service, and never write a hook that posts a turn's reply; a plugin that answers where an event came from is a `ReplyChannel`. The destination comes from the turn's stored `origin_event_id`, never from the model or a plugin.
- A plugin whose bots can write elsewhere takes the role `Channels`. Answering with text needs no grant. Writing elsewhere needs the plugin's permission and the requirements that `open_channel` returns, checked on every call, and files need the file permission everywhere. `list_channels` is a convenience, so never rely on it for access.
- Plugins never check for each other by name. Declare what one offers as an event trait or a property, and ask the registry for that. When a plugin needs work that another may offer, it emits its own `<noun>.requested` event and checks `registry.handled`; the one plugin that does the work lists the event in `Plugin::handles`. Depend on another plugin's crate only when one can't work without the other.
- Ingress goes through `POST /events/<plugin>` to `EventSource::receive`, which only verifies and parses, or through a plugin that `listens`. Both hand their events to `HostedPlugin::take_in`. A listener acknowledges an event to its service only after Core confirmed that it is stored. Other routes go under `/plugins/<name>`.

## Tools

- Prefer official MCP tools when they meet the integration's identity, scope and delivery requirements. Run third-party tools on external MCP servers with scoped credentials.
- Declare the allowed tools in `Plugin::permissions`, upstream ones by exact prefixed name. Plugin tools start denied and Core's own start allowed. A suggested default never grants access.
- Tools default to `external_write = true`. Use `context.operation_id` where a provider accepts a client ID. Mark a tool that changes nothing at all `read_only`, and a purely transactional one `external_write = false`.
- Mark tools that read or write files on the bot's computer `requires_workspace` and use `context.files()`.
- Mark a tool that hands out power `confirm`. A tool that can run many others names the real one with `resolves`, so Core checks, shows and records that one. Mark a tool of Core's own `opt_in` when a bot should have it only once an owner allows it. Every other one starts allowed.

## Security

Core faces the internet, and bots read text that anyone may have written.

- Every route takes the caller as a parameter (`CurrentUser`, `AdminUser`, `UsableBot`, `OwnedBot`, a worker's credential or a verified signature). One that is open to everyone returns nothing worth reading. Answer the same for a thing that is hidden and one that doesn't exist.
- Bound whatever a caller controls: body size, time, rows, connections, memory and money. Hold no database connection while a caller sends its body; `Json<T>` in `tanuki::http` sees to that.
- A model's request carries no authority of its own. Check the people behind the turn, and fail closed when there are none.
- Decide who sees a conversation when it is read. A channel can turn private after a message was stored, so call `Visibility::settle_actor` before storing anything by visibility, and keep one memory actor per session. Private conversations are never seen from public ones.
- Send credentials only to the address they belong to, and only over HTTPS or loopback. Check an address that someone else chose with `protocol::is_public_page`, or `is_public_address` once it is resolved, and check redirects too.
- A bot's commands run only on its computer, and the computer is the boundary: a VM or sandbox where the platform has one, no credentials of the platform, and closed network rules that the computer checks before it runs anything. Never downgrade isolation silently, and never put a Tanuki token on a computer.
- An adapter decides everything about the platform itself, touches only what it made, and gives a compromised Core no more than a limited number of ordinary computers. Core never dials a computer itself.
- Core treats a computer like a stranger: pin its certificate, bound the size and time of each answer, and parse nothing it sends without a schema.
- Pin actions to a commit and downloads to a checksum.

## Health probes

`/livez` checks nothing but the process. `/readyz` checks only infrastructure the service owns, never model providers. `/startupz` also checks that the database has every migration.

## Database

- Write the next numbered `.sql` file by hand, in `crates/core/migrations` or the plugin's own `migrations`. Never edit a migration that has reached `main`; add a new one.
- Run `cargo xtask prepare` after changing a query, and commit the `.sqlx` folders it updates. It needs the server that `cargo xtask database` starts.
- Enums stored by their uppercase name use `stored_by_name!`. Use `Json<T>` for a JSON column with a known shape.

## Bots

- A team decides who can work together and never grants access. The leader's limits, lock and control row cover the team's work, while `turn.bot_id` is the bot that works. A teammate's turn checks every participant's access at each tool call.
- Never write a list of models in Core. Workers say which models and thinking levels they offer, admins create the models that bots use from those, and `Models` joins the two in a `ModelCatalog` whenever someone asks.
- Start a new session when changing runtimes. Core starts over when a stored `session_format` changed.
- The raw transcript in `memory_messages` is never extracted or summarized.
- Never store rendered avatars; rasterize the parts in `crates/tanuki/avatars` when a PNG is needed.
- `crates/core/templates` holds the templates for new bots. A bot is a copy, so nothing may depend on the template it came from. Describe services by what they do, never by a plugin's name.
- Pin upstream skills to a commit and include their license. Keep integration guidance in the plugin's `skills/<name>/`.

## Verification

Before finishing, run `cargo xtask check`. Tests create their own databases on the server that `TANUKI_TEST_DATABASE_URL` names; use a disposable one.
