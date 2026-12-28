# Plugins

Each plugin is a crate in `plugins/<category>/<name>`, or [a program of its own](#a-plugin-as-its-own-program) in any language. Enable the ones you want by name, as in `TANUKI_PLUGINS=chat,memory`.

| Category | Plugins |
| --- | --- |
| `models` | [Amazon Bedrock](models/bedrock/README.md), [Claude Code](models/claude_code/README.md), [Codex](models/codex/README.md) and [OpenAI-compatible services](models/openai_compatible/README.md). [Model providers](#adding-a-model-provider) are linked into the worker instead of Core |
| `integrations` | [Composio](integrations/composio/README.md), [Datadog](integrations/datadog/README.md), [GitHub](integrations/github/README.md), [Google Drive](integrations/google_drive/README.md), [iMessage](integrations/imessage/README.md), [Linear](integrations/linear/README.md), [Sentry](integrations/sentry/README.md), [Slack](integrations/slack/README.md), [Telegram](integrations/telegram/README.md) |

Tanuki's own features are plugins too. They are crates in [`crates/features`](../crates/features), always linked and enabled by the same names: [Activity](../crates/features/activity/README.md), [Agent access](../crates/features/agent_access/README.md), [Archive](../crates/features/archive/README.md), [Chat](../crates/features/chat/README.md), [Computers](../crates/features/computers/README.md), [Dashboard](../crates/features/dashboard/README.md), [Maintenance](../crates/features/maintenance/README.md), [Memory](../crates/features/memory/README.md), [Outcomes](../crates/features/outcomes/README.md), [Schedules](../crates/features/schedules/README.md), [signing in](../crates/features/auth/README.md), [Skill packages](../crates/features/skill_packages/README.md), [worker pools](../crates/features/remote/README.md) and [Workflows](../crates/features/workflows/README.md).

## A plugin in one file

This one counts the turns each bot finished and lets a bot ask for its number.

```rust
use tanuki::prelude::*;

mod queries;

#[plugin("tally")]
#[derive(Default)]
pub struct Tally;

#[async_trait]
impl Plugin for Tally {
    fn permissions(&self) -> Vec<ToolPermission> {
        TallyTool::permissions()
    }

    fn migrations(&self) -> Option<&'static Migrator> {
        Some(&MIGRATIONS)
    }

    async fn turn(&self, scope: &Scope, _context: &ToolContext) -> Result<PluginTurn> {
        let tally = scope.get::<TallyService>().await?;
        Ok(PluginTurn::default().tool(Arc::new(TallyTool { tally })))
    }
}

#[hooks]
impl Tally {
    #[hook]
    async fn count_turn(&self, turn: On<BotTurnCompleted>, db: Db) -> Result {
        queries::create_count(&db, turn.turn.bot_id).await
    }
}

#[derive(Service)]
pub struct TallyService {
    db: Db,
}

impl TallyService {
    async fn count(&self, bot: &Bot) -> Result<TallyDetail> {
        Ok(TallyDetail { turns: queries::count_turns(&self.db, bot.id).await? })
    }
}

#[schema]
pub struct TallyDetail {
    pub turns: i64,
}

pub struct TallyTool {
    tally: Dep<TallyService>,
}

#[tools("tally", read_only)]
impl TallyTool {
    #[tool("Say how many turns you have finished.")]
    async fn count_turns(&self, context: &ToolContext) -> Result<TallyDetail> {
        self.tally.count(&context.bot).await
    }
}
```

Nothing registers these parts by hand. `#[plugin]` makes the plugin loadable by name, `#[hooks]` declares its hooks, and Core builds `TallyService` for each hook, request or turn that asks for it.

Copy the feature or bundled plugin closest to yours.

| To build | Copy |
| --- | --- |
| Tools, storage and a dashboard page | [Memory](../crates/features/memory) |
| A connected service | [Datadog](integrations/datadog), [a program of its own](#a-plugin-as-its-own-program) |
| A model provider | [Bedrock](models/bedrock), or [Codex](models/codex) for one that drives a program |
| A chat service or anything that replies | The [pager example](../crates/testing/examples/pager.rs), and [`chat`](#chatting-from-a-program) for a program |

## A plugin as its own program

A plugin can also run outside Core, in any language and without a build. It is a folder with a `plugin.json` and a program that serves its tools over MCP. [`dice`](../examples/folder/plugins/dice) is one in Python to copy, and [Datadog](integrations/datadog) one in Rust. [Linear](integrations/linear) adds writes, events and an upstream MCP server. Put yours in `plugins/<name>/` of [your own folder](../examples/folder/README.md#plugins-in-any-language).

```json
{
  "name": "dice",
  "description": "Rolls dice for a bot",
  "run": ["uv", "run", "--script", "main.py"],
  "tools": [{ "name": "roll_dice", "description": "Roll dice and add them up.", "read_only": true }]
}
```

| Field | Meaning |
| --- | --- |
| `run` | The command, started in the plugin's folder. The image has Python, `uv` and Node.js |
| `tools` | Every tool a bot can be granted. `read_only`, `confirm` and `external_write` work as in [Tool permissions](#tool-permissions), `requires_workspace` as in [Using the workspace](#using-the-workspace). `server` marks a tool of an upstream MCP server, named as `<server>_<tool>`. `result_schema` describes the answer of a read-only tool, so workflows can be tested without calling it |
| `connection` | JSON Schemas for `credential`, `settings` and `bot_settings`, which become the forms in the dashboard. `checkable` calls `/check` before a connection is saved. A change to a field in `credential_bound_fields` asks for the credential again |
| `events` | [The events the plugin emits](#events-and-hooks-of-a-program) |
| `hooks`, `schedules` | [Work it does when something happens](#events-and-hooks-of-a-program), or at set times |
| `webhook`, `routes` | [What it serves over HTTP](#webhooks-and-routes-of-a-program) |
| `action` | Lets a workflow deliver its result here: `label`, `title_label`, `target_hint`, the `tool` that writes and the event that is its `receipt` |
| `external_delivery` | `true` lets a workflow that the plugin's events start deliver to other services |
| `chat` | [Answers and channels](#chatting-from-a-program) |
| `database` | `true` for [tables of its own](#storing-data-from-a-program) |
| `environment` | The variables the program reads. Each starts with `TANUKI_<NAME>_`, such as `TANUKI_DICE_SIDES`. Set them on Core, which passes them on. The program sees no others of Tanuki's |
| `open_permissions` | [Permissions with names that aren't known in advance](#running-tools-that-arent-known-in-advance), as `{ "pattern", "except", "description", "external_write", "read_only", "group" }`. A named group in the pattern fills `{name}` in the description and the group |

A `skills/` folder next to it works as in any plugin.

One program, the plugin host, runs all of them. It starts a plugin at its first call, starts it again if it ends or its settings change, and stops it after an hour without use. Nothing in its memory lasts, and neither does a background task. The plugin listens on `127.0.0.1` at `PORT` and answers these requests. Only `/mcp` is required, and a 404 means that the plugin doesn't offer the rest.

| Path | Asked | Answers |
| --- | --- | --- |
| `/mcp` | MCP over Streamable HTTP, without sessions | The tools. A result can be an image |
| `POST /turn` | Before a turn, with the context | `instructions` for the bot, the names of the `tools` it gets this turn, and upstream `servers` with `name`, `url` and `read_prefixes` |
| `POST /check` | `credential` and `settings` | `{}` when they work |
| `POST /token` | `context`, the `server`, and in `refused` the last token if the server refused it | The `token` for an upstream server |
| `POST /deliver` | `context` without the credential, `target`, `text` and `title` | The `arguments` for the tool of `action`, or none when the bot may not write there |
| `POST /resolve` | `context`, `tool` and `arguments`, for a tool with `resolves` | `resolved` with the `permission` and `arguments` of the real call, as in [Running tools that aren't known in advance](#running-tools-that-arent-known-in-advance) |

The context is `bot`, `connection` with its credential and settings, the `origin` event the turn answers, `speaker_user_id` and `participants`, and `operation_id`, which stays the same when a call is retried. A tool that checks people checks every one of `participants`. It refuses an empty list and the nil UUID, which stands for someone Tanuki doesn't know. A tool call carries the context in `_meta["tanuki/context"]`. A tool returns its events in `_meta["tanuki/events"]`, and Core stores them in the same transaction as the result. A failure is `{ "message", "permanent", "unwritten" }`, in `_meta["tanuki/failure"]` of a tool's error or as the body of any other status than 200. `unwritten` promises that the service did nothing, so Core may try again.

The plugin itself enforces what its settings allow, on every call. In Rust, [`tanuki-plugin`](../crates/plugin/src) does the wire format: implement `Plugin` and call `serve`. `parse` reads and checks settings, and `render` fills in a prompt template. The [messages](../crates/protocol/src/plugin.rs) list every field.

### Events and hooks of a program

```json
{
  "events": [{ "type": "dice.roll.requested", "schema": { "type": "object", "properties": { "bot_id": { "type": "string" }, "sides": { "type": "integer" } } } }],
  "hooks": [{ "name": "roll", "event": "dice.roll.requested", "partition": "dice:{bot_id}", "external_write": true },
    { "name": "clean", "event": "schedule.fired", "when": { "name": "dice.clean" } }],
  "schedules": [{ "name": "dice.clean", "cron": "0 0 4 * * *" }]
}
```

An event's `type` starts with `<name>.`. Core fills in `bot_id` and `connection_id` when the schema has them, and an event with `bot_id` acts for that bot. `$ref` works inside the schema only.

| Field of an event | Meaning |
| --- | --- |
| `trigger_fields` | The fields a workflow can filter on, such as `file.id` |
| `starts_workflows` | `false` hides the event from workflows |
| `store_unmatched` | `false` drops the event when nothing listens |
| `conversational` | Bots can be subscribed to it, and it [carries a conversation](#chatting-from-a-program) |
| `personal` | Only the person in `user_id` may start workflows from it |
| `activity` | [Activity](../crates/features/activity/README.md) lists it |
| `signal` | Reported by a connected service, with a `message` and the `binding` it came through. Workflows act on it while that connection is assigned |
| `reaction` | A person's reaction to an answer, with `bot_id`, `request_id`, `actor_id`, `emoji` and `added` |
| `narrows` | A conversation became private: `conversation_prefix` and `memory_actor_id`, as templates |
| `needs` | A name from `environment`. The event isn't offered while it is unset |

A hook works as [in a crate](#following-a-request) and can name the plugin's own events and Core's. A schedule arrives as `schedule.fired`. `when` compares fields of the event, as in `{ "credential_changed": true }`, and a list means any of its values. `partition` is a template over the fields. `external_write` and `silent_failure` mean the same as in Rust.

`POST /hook` gets `hook`, `event`, `operation_id`, `attempt` and `final_attempt`, and answers `{ "events": [] }`. Each event is `{ "type", "key", "data" }`, and can have `occurred_at`, `delay_seconds`, `bot_id`, `connection_id`, `subscription_ids`, which limits who it reaches, and `result` for a workflow that waits for it. The program commits its own work before it answers. When the answer is lost, Core calls again with the same `operation_id`, so make the work safe to repeat and give events a `key`.

### Webhooks and routes of a program

With `"webhook": true`, `POST /events/<name>` reaches the program as `POST /receive`, with every header and the raw body in `body_base64`. Check the signature there. The answer is `{ "status", "headers", "body_base64", "events" }`.

```json
"routes": [{ "method": "GET", "path": "/bots/{name}/rolls", "access": ["usable_bot"], "dashboard": true }]
```

A route answers at `/plugins/<name><path>`, and with `dashboard` for the dashboard too. Core checks `access` before it calls `POST /request`, and passes `user`, `bot` and `parameters`. All of the list must hold: `user`, `admin`, `usable_bot`, `editable_bot`, `owned_bot` or `public`. A `public` route returns nothing worth reading. The program checks everything else, and can answer with events too.

### Chatting from a program

`chat` makes a plugin somewhere people talk to bots. Read [Replying to events](#replying-to-events) and [Offering channels](#offering-channels) first: the same rules hold, and the paths below stand for the methods there.

```json
"chat": {
  "origin": "pager.message.received",
  "receipt": "pager.message.posted",
  "target_hint": "A pager number",
  "channels": { "permission": { "name": "send_page", "description": "Page someone", "external_write": false, "arguments": ["target", "text"] }, "max_characters": 500 }
}
```

`origin` is the event that starts a conversation. It is `conversational`, and every one is emitted with `conversation`: `key`, `actor_id`, `memory_actor_id`, `starts_turn`, the `target` for writing there later, and `author_bot_id` when a bot wrote it. Core uses `author_bot_id` and a `receipt` with the same key to stop bots from answering each other forever. The `receipt` needs a field `bot_id`. The `arguments` of the permission name everything `open` answers and `text`. `channels` can have `files` with an `ability` and a `permission` whose `arguments` are `path` and `text`.

| Path | Does |
| --- | --- |
| `POST /compose` | Writes the turn's input from the event: `context`, `text`, `steerable` and `addressed`, or nothing to stay out |
| `POST /initiator` | Says who is behind the event |
| `POST /conversation` | Gives the conversation of an event stored before it had one. Needed only for a plugin that was once a crate |
| `POST /reply` | One `step`: `post_message`, `end_turn`, `post_notice`, `mark_hop_limit` or `refuse_access` |
| `POST /channels/list`, `/describe`, `/open`, `/post` | The channels. `open` answers the `target` in its normal form, `arguments` and `requirements` |
| `POST /subscription` | With `subscription_check`: `refused` says why a bot can't subscribe |
| `POST /related` | With `related_events`: the event that this one belongs to |

Declare no hooks for these. A call that was lost after it was sent counts as posted, so nobody gets a message twice.

### Storing data from a program

With `"database": true` the program gets `DATABASE_URL`, a login of its own that reaches only its schema `plugin_<name>`. Put numbered SQL files in `migrations/` next to `plugin.json` and name tables without a schema. `tanuki migrate` creates the login and applies the files, and the startup probe fails while one is missing. In Rust, the feature `database` of `tanuki-plugin` has `database()`, and `cargo xtask prepare` covers the queries.

Tables that the plugin had as a crate move there the first time, with their history. So never rename or edit a migration when you turn a crate into a program.

Core needs `TANUKI_SECRET_KEY`, from which it derives the passwords, and [a login that may create others](../crates/core/README.md#plugins-with-data-of-their-own).

### Asking Core

Each request holds `core`: a `url`, a `token` for the time of the call, the `public_url` people use, and `turn_timeout_seconds`. In a tool call it is in the context. Send `POST <url>/plugin-api/<question>` with the token as a bearer token and a JSON body. In Rust it is `Core`.

| Question | Answers |
| --- | --- |
| `bots/find`, `bots/list`, `bots/describe`, `bots/may-use`, `bots/may-edit` | Bots and who may use them |
| `users/find`, `users/linked` | A person, by email, ID or the ID in the plugin's service |
| `connections/of-bot`, `connections/list`, `connections/assignments` | The plugin's own connections |
| `connections/create` | Adds one, only while answering `/request` for an admin |
| `events/get`, `events/find`, `events/caused` | The plugin's own events and what they led to |
| `events/emit` | Stores events before the call ends. A key that exists is ignored |
| `subscriptions/list`, `subscriptions/ensure` | Who listens to the plugin's events |
| `turns/last`, `notices/tell-requester` | The last turn of a conversation, and a note to whoever asked |
| `permissions/granted`, `permissions/decide`, `deliveries/require` | What a bot may do with the plugin |
| `secrets/seal`, `secrets/open` | Encrypts a value before the plugin stores it |
| `avatars/draw`, `files/read` | A bot's picture, and a file of a message |
| `workspace/read`, `workspace/write` | Files on the bot's computer, in `/turn` and tools with `requires_workspace` |

A plugin sees only what is its own. Prefer answering with events to `events/emit`.

### Bundling and running it

To bundle one with Tanuki, put it in `plugins/<category>/<name>` and name its crate and program `tanuki-<name>`. The images and releases include every folder there with a `plugin.json`, its `skills` and its `migrations`.

The dashboard shows pages of bundled programs, from a [`dashboard/` folder](#adding-dashboard-pages). It can't show pages of a program in your own folder.

To run one from a checkout, start the host next to Core with the same token and folders:

```sh
export TANUKI_FOLDER=~/tanuki TANUKI_BUNDLED_PLUGINS=$PWD/plugins/integrations
export TANUKI_PLUGIN_HOST_TOKEN=$(openssl rand -hex 32) TANUKI_PLUGIN_HOST_URL=http://127.0.0.1:7438
cargo build --workspace --all-features --bin tanuki --bin tanuki-plugins --bin tanuki-linear
PATH=$PWD/target/debug:$PATH tanuki-plugins &
TANUKI_MORE_PLUGINS=dice target/debug/tanuki
```

## Setting up the crate

1. Create `plugins/<category>/<name>` with a `Cargo.toml` like [Memory's](../crates/features/memory/Cargo.toml). The crate is named `tanuki-<name>`. The workspace picks it up. `#[schema]` needs `garde` listed next to `tanuki`.
2. Add it to `crates/server/Cargo.toml` as a Cargo feature and to its `main.rs`, so the default binary links it.
3. Keep one file per concern: `schema.rs`, `events.rs`, `errors.rs`, `models.rs`, `queries.rs`, `service.rs`, `tools.rs`, `routes.rs`. Leave out what you don't need. `lib.rs` holds the plugin itself and reads as its summary.
4. Put templates in `prompts/`, skills in `skills/<name>/`, dashboard pages in `dashboard/` and SQL in `migrations/`.

### A plugin of your own

A plugin can live in any repository. Put the crate in [a folder of your own](../examples/folder/README.md#plugins-and-model-providers) and build it into Tanuki with one command. You write no `main`, change nothing here and need only Docker. [`notes`](../examples/folder/plugins/notes) is a plugin to copy, and [`parrot`](../examples/folder/plugins/parrot) a model provider.

For an editor and tests, check out the release you build for and link your crates into it. They then belong to its workspace:

```sh
git clone --branch v<version> https://github.com/ruicaridade/tanuki && cd tanuki
ln --symbolic ~/tanuki/plugins plugins/own
cargo test --package <name>
```

### An application of your own

To configure a plugin in code, or to leave bundled ones out, write the binary yourself. Depend on `tanuki` and `tanuki-core` from this repository, pinned to a release:

```toml
[dependencies]
tanuki = { git = "https://github.com/ruicaridade/tanuki", tag = "<release>" }
```

The `main` links each plugin:

```rust
use tanuki_core::Tanuki;
use {tanuki_forecast as _, tanuki_memory as _};

#[tokio::main]
async fn main() -> tanuki::Result {
    Tanuki::from_env()?.run().await
}
```

Plugins listed in `TANUKI_PLUGINS` or `TANUKI_MORE_PLUGINS`, or [turned on in the dashboard](../crates/core/README.md#settings-in-the-dashboard), load by name. Pass one that needs configuration in code to `Tanuki::plugin`. Plugin crates run with Core's privileges, including its database and secrets, so link only code you trust.

## Trying it out

[`Rehearsal`](../crates/testing/src/rehearsal.rs) starts Core in one process with a new database, a scripted model and an admin. The [pager example](../crates/testing/examples/pager.rs) is a complete chat plugin that uses it to show an answered, a failed and a refused message:

```sh
TANUKI_TEST_DATABASE_URL=postgres://tanuki:tanuki@127.0.0.1:5432/postgres \
  cargo run -p tanuki-testing --example pager
```

## Dependencies

Hooks, routes and services ask for what they need by type.

| Take | To get |
| --- | --- |
| `Db` | The transaction of this hook, request or turn |
| `EventSink` | A way to emit events in that transaction |
| `Dep<ForecastService>` | A service that derives `Service`. Its fields are its own dependencies |
| `Dep<ForecastApi>` | Something `start` supplied for as long as Core runs |
| `Dep<dyn Bots>` | One of [Core's services](../crates/tanuki/src/services.rs) |
| `Dep<Context>` | Settings and the plugin registry |
| `Dep<dyn Models>` | The models that bots can use now, and `offer` to change what a runtime has |
| `HookContext` | In a hook: whether this is the final attempt, the operation ID and checkpoints |
| `CurrentUser`, `AdminUser`, `UsableBot`, `EditableBot`, `OwnedBot` | In a route: who is asking, and the bot in the path if they may use it |

Mark a function `#[provider]` when building something takes more than filling its fields. Core checks all of this at startup and names what is missing.

Open clients and caches in `start`:

```rust
async fn start(&self, starting: &mut Starting) -> Result {
    let settings: ForecastSettings = from_env("TANUKI_FORECAST_")?;
    starting.supply(Arc::new(ForecastApi::new(settings)?));
    Ok(())
}
```

`starting.on_stop(...)` closes them again.

## Adding routes

Return them from `routes`. Core serves them under `/plugins/<name>`.

- `CurrentUser` and the types built on it answer 401 without a signed-in person and 429 once that person has sent too many requests.
- `UsableBot`, `EditableBot` and `OwnedBot` answer 404 when there is no such bot or the person has no access to it, and 403 when their access is too low.
- Core adds protective headers to every answer that doesn't set them itself. They forbid caching, framing, scripts, styles and forms. A route that returns HTML sets its own `Content-Security-Policy`, and one that may be cached its own `Cache-Control`.

Text declared with `text!` refuses control characters other than tabs and line breaks. If you store text from outside in your own tables without it, pass it through `tanuki::db::storable_text` or `storable_json`, because PostgreSQL refuses the null character.

## Storing data

Write numbered SQL files in `migrations/` and return `sqlx::migrate!()` from `migrations`. Table names start with the plugin's name. Each plugin keeps its own history in `tanuki_migrations_<plugin>`. A crate that registers several plugins returns one `schema_name` from all of them, so they share tables and a history. `tanuki migrate` applies Core's and then every enabled plugin's, and the startup probe fails while one is missing. Cargo doesn't notice a file added to an embedded folder, so name each of `migrations`, `prompts` and `skills` that the plugin has in a `build.rs`, as in `println!("cargo::rerun-if-changed=migrations");`.

`query!` and `query_as!` check each statement against the database in `DATABASE_URL` when the crate compiles, or against the saved results in the `.sqlx` folder of the crate. Run `cargo xtask database` once, and `cargo xtask prepare` after changing a query.

## Adding dashboard pages

Export the pages of a feature or a bundled plugin from `dashboard/index.tsx`. A plugin that lets people talk to bots somewhere else exports a `channel` instead of a page, and its component becomes a section of the shared **Channels** page. `cargo xtask dashboard` compiles them into the dashboard, which shows them while the plugin is enabled. The [dashboard's README](../crates/features/dashboard/README.md#extend-the-dashboard) has an example.

A plugin that lives elsewhere builds its pages with the [dashboard SDK](../crates/features/dashboard/web/sdk/README.md), takes the role `DashboardFrontend` and returns the built files, as [Memory](../crates/features/memory) does:

```rust
#[derive(Embed)]
#[folder = "dist"]
#[allow_missing = true]
struct Dashboard;
```

Either way, the plugin works without a dashboard. Keep authorization on the plugin's own routes.

## Signing people in

A plugin that recognises people takes the role `IdentitySource` and returns a `VerifiedIdentity` from `identify`. For sign-in in the browser, name the route that describes it in `browser_sign_in`. If the browser has to call your provider, return those addresses from `browser_addresses`. The dashboard's page can connect only to Tanuki and to the origins of those addresses. [OpenID Connect](../crates/features/auth/README.md#openid-connect) does both.

## Dispatching turns

A `Runtime` dispatches turns. Its models are the ones it returns from `models` and the ones offered to `Models::offer` under its name while Core runs, each filtered by `allows_offer`. Core stores the offers. Admins [create models](../crates/core/README.md#models) from them, and the model catalog resolves each bot's model to a registered runtime. Workers in that runtime claim compatible turns. Override `drain` to finish running turns before Core shuts down. The [worker](../crates/worker/README.md) owns the agent loop, and [model providers](#adding-a-model-provider) own model clients.

Core gathers instructions, skills and authorized tools. Workers receive skills with the assignment and reach tools over MCP. Isolated turns omit conversation history, steering and tools. They can request structured output.

Core stores the returned state with its runtime name and harness type. Start a new session to switch runtimes.

## Adding a model provider

A model provider connects the worker's agent loop to a service that hosts models. It is a crate of its own, in this repository or any other, and depends only on `tanuki-provider`. It never runs in Core. The worker sends Core whatever `models` returns, and admins create the models that bots use from that list.

```rust
use std::env::{VarError, var};

use tanuki_provider::rig_core::providers::openai::{OpenAI, OpenAIConfig};
use tanuki_provider::rig_core::providers::openai::wire::Dialect;
use tanuki_provider::{
    ChatModel, ModelChoice, ModelError, ModelRequest, Provider, SetupError, async_trait,
};

const EXAMPLE: Dialect = Dialect::gateway("example", "https://models.example/v1", "EXAMPLE_API_KEY");

tanuki_provider::provider!("example", Example::from_environment);

pub struct Example(OpenAI);

impl Example {
    async fn from_environment() -> Result<Self, VarError> {
        Ok(Self(OpenAIConfig::with_key(&EXAMPLE, var(EXAMPLE.api_key_env)?).client()))
    }
}

#[async_trait]
impl Provider for Example {
    async fn models(&self) -> Result<Vec<ModelChoice>, SetupError> {
        let listed = self.0.list_models().await.map_err(SetupError::new)?;
        Ok(listed.data.into_iter().map(|model| model.id.into()).collect())
    }

    fn select(&self, wanted: ModelRequest<'_>) -> Result<ChatModel, ModelError> {
        Ok(ChatModel::new(wanted.model, self.0.chat(wanted.model)))
    }
}
```

This is a whole provider for a service with OpenAI's chat API. The bundled [OpenAI-compatible provider](models/openai_compatible/README.md) already covers most of them, so write one only for what it can't do. The example needs `rig-core` as a dependency with the features `reqwest` and `rustls`, which add the HTTP client.

`select` returns a `ChatModel` around any [Rig](https://github.com/0xPlaygrounds/rig) completion model, one of Rig's own or yours. To stream an answer, or to change a request or an error, implement `Chat` and pass it to `ChatModel::from_chat`, as the [OpenAI-compatible provider](models/openai_compatible/src/chat.rs) does. Add what Rig doesn't know:

| Call | To set |
| --- | --- |
| `with_fields` | The provider's own request fields, such as one that depends on `wanted.thinking` |
| `with_effort` | How hard the model thinks. `effort` turns `wanted.thinking` into Rig's value |
| `with_context_window` | The context window, 200,000 tokens when nobody knows it |
| `with_price` | Dollars per million tokens. Without a price, a bot can't be limited in dollars |
| `with_price_catalogue`, `priced_like` | A provider in the [genai-prices](https://github.com/pydantic/genai-prices) catalogue, and a similar model to price a new one by |
| `with_cache` | How long prompts are cached, `Short` by default |

The worker calls `models` once, when it starts, and stops if that fails. Return at most `OFFERED_MODELS`, each with an ID and a name of up to 200 characters, and only models that can call tools. The summary is what admins choose by, so keep it short. `ModelChoice::with_thinking` lists the thinking levels a model accepts and its default, and `with_efforts` reads them from Rig's catalogue. A model without levels offers no choice, and `wanted.thinking` is then empty.

Return `true` from `takes_unlisted` when `select` accepts IDs that `models` didn't list, so admins can type one. When the list is empty and `takes_unlisted` is `false`, the operator has to name the models in `TANUKI_WORKER_MODELS`.

The error decides what happens to the turn:

| Return | For | What happens |
| --- | --- | --- |
| `ModelError::Provider` | An error from Rig | A rate limit, an outage or a dropped connection is tried again after 10 seconds, a minute and five minutes. When it says that the conversation is too long, the worker summarizes the conversation and asks once more. Any other refusal ends the turn |
| `ModelError::Unknown` | A model you don't have | The person is told to choose another |
| `ModelError::Refused` | Anything else that trying again can't help, such as a rejected key | The person reads your sentence |
| `ModelError::Disconnected`, `ModelError::Answer` | A program that stopped, or an answer that can't be used | The turn is tried again |

Write your own sentence in `Refused`, because the service's text can repeat the key. Send credentials to the configured address only: a client that follows redirects can carry them to another host.

A failure from `from_environment` stops the worker with its message. `open_session` and `open_checkpoint` have defaults, so write them only to read conversations saved in another format.

### Accounts of single bots

A provider can use an account that belongs to one bot. `wanted.bot` says which bot asks. Implement `Accounts` and return it from `accounts`:

- `kind` names the service and the ways to sign in.
- `sign_in` calls `page.show` with the link, and with a code to enter there if there is one. If the person gets a code instead, set `wants_code` and wait for `page.code`. It is dropped when the owner cancels or after 15 minutes.
- `sign_out` erases what the provider kept for that bot. It also runs after a cancelled or failed sign-in and when the bot is deleted. Return an error only when the login may still be there: Core tells the owner and asks again every minute.

The dashboard shows the sign-in on the bot's profile, and a bot without a login refuses its turns with that reason. Keep each login where only that bot's requests use it, and never log it.

### Programs that answer for a model

Turn on the feature `programs` when a program on the worker answers instead of an HTTP service. Implement `Program`, which starts a conversation, and `Talk`, which answers one request, and let `Conversations` do the rest. It keeps a process for the next request of its conversation, and starts a new one with a transcript when that process is gone. `isolated` starts a program without the worker's environment, and `Homes` gives each bot a folder of its own. [Codex](models/codex/src) is an example.

A program gets a `Stay` when it opens a conversation. Pass it to `Lines::start`, or to `Running::start` for a program that doesn't speak in lines of JSON. It lasts until the process has ended. `Conversations::close` stops a bot's conversations, waits for their processes and holds new ones back until you drop what it returns. Call it before you erase or replace a login.

Turn off the program's own tools. The agent loop runs every tool, which is what makes approvals and recovery work.

The worker's disk holds every bot's login, and text from a chat or a web page reaches the program. Make sure the program never reads a file because a text names it, as Claude Code does for `@/path`. Test that with the real program, as [Codex](models/codex/tests/mentions.rs) and [Claude Code](models/claude_code/tests/mentions.rs) do.

### Running it

[Build it into a worker](../examples/folder/README.md#plugins-and-model-providers), or link the crate into a [worker binary](../crates/worker/README.md#model-providers) of your own, and start it with `TANUKI_WORKER_PROVIDER=example`. Core needs no change and no rebuild: register a runtime named `example` in [`TANUKI_RUNTIMES`](../crates/features/remote/README.md).

## Replying to events

A bot speaks by calling Core's `send_message` tool. Everything else it writes in a conversation is private, and a turn that sends nothing stays quiet. A turn can send several messages, and each one is an event that a plugin posts, in order, even while the turn is still running.

A plugin whose events can carry a reply takes the roles `Observer` and `ReplyChannel`. Set `Origin` to the event that starts a conversation and return your `Replies` from `replies`. The role declares the hooks, loads the origin event and calls the matching method:

- `post_message` posts one message: `message.text`, `message.files` or both. It runs once per message, so make one write in it. Record `message.speaker_user_id` as the person behind the message, never the turn's initiator.
- `end_turn` runs when the turn has completed, after its messages. Use it to clear a typing sign.
- `post_notice` posts what Core has to say when something fails or an answer is missing.
- `refuse_access` and `mark_hop_limit` explain why a bot doesn't answer. Return `true` from `refuse_access` when it told the person, so the event log says so.

Set `reply_receipt` only when workflows need a result from the posted message. A subscription to any other event must use `delivery: none`, so an answer can never disappear.

Set `addressed` on the `TurnInput` when a person spoke to the bot itself, as in a private message or a mention. The bot ends such a turn by setting `end_turn` on its last message, or by calling `send_message` with nothing but `end_turn` to stay quiet. When it does neither, Core reminds it once. If that brings no answer either, Core posts a notice, so nobody waits for an answer that never comes.

Use the role to send an answer somewhere else. A plugin that shows answers from Tanuki's own events doesn't need it. [Chat](../crates/features/chat) reads each answer from the event log and only tracks the status of its threads.

## Offering channels

Take the role `Channels` when bots should be able to write in places other than the conversation they answer. Bots then reach those places with `send_message` and its `channel`, and workflows can deliver there. Don't add a send tool of your own.

A channel's address is `<plugin>:<target>`. You define the target, and Core and the bot copy it without reading it. The role asks for:

- **`posting`** declares what your channels take: the permission to write there, the longest text and, when they take files, a second permission with the number of files and the largest size of each one and of all together. Core tells bots about these limits, and checks them before anything is posted. A bot hears about files only when its owner allows them and it has a workspace. Return `self.posting().permissions()` from `Plugin::permissions`, so owners can grant them. They start denied. They cover writing elsewhere and sharing files; answering with text needs none.
- **`conversation_target`** gives the target of the conversation an event came from, or `None` when nobody should write there later.
- **`list_channels`** gives the channels a bot can use, each with a label that a person would recognise. Core shows a private one only to turns that belong to it, so set `memory_actor_id` as your messages do and treat a channel as private when you don't know. When every channel is private, leave the list out, because no other turn could see it.
- **`describe_channel`** gives the same details for one target. Core uses the label when it tells people that a message there got lost, and only if they may see the channel. Without it, the notice says "another channel".
- **`open_channel`** reads a target that a bot or a workflow gave and returns `None` when it isn't one. Return the target in its normal form, the arguments that an owner's rules can restrict, and the `ToolRequirements` that must hold, such as a subscription to that channel. Core checks them on each call and again after an approval, for targets that aren't on the list too. A bot gets the same answer for a target you refuse and for one that its permissions or requirements refuse, so it can't find out which channels exist.
- **`post`** posts one message in a hook that is an `external_write`. When it finally fails, Core emits `bot.message.failed` and tells the conversation that asked.

Messages carry files as `MessageFile`. Core keeps the content in the database, so a retry or a restart still finds it. Read each file with `Dep<dyn MessageFiles>` when you need it, one at a time. Core deletes them once the message is posted, or after 7 days if it never was. A bot can have 100 files and 200 MB waiting, and more are refused until some are posted.

`target_hint` from `ActionInfo` describes a target to people who set up a workflow, and to a bot that gave a wrong one. A program gives it in [`chat`](#chatting-from-a-program).

## Writing to an outside service

Declare a hook that posts, comments or creates something outside Tanuki with `#[hook(external_write)]`. Core then runs it once. If it fails, Core assumes that the write may have happened and never repeats it, so nobody sees the same comment twice.

Tell Core when you know better. An error marked `#[failure(unwritten)]` promises that the service did nothing, and Core tries again with growing delays. Add `permanent` when trying again can't help. For an HTTP client, `WriteError` makes that choice:

```rust
let response = WriteError::check("Forecast", self.client.post(url).json(&body).send().await).await?;
```

It treats a failed connection and a rate limit as unavailable, an invalid request as refused, and a timeout or a server error as uncertain. Make only one write per hook, or an error in the second would repeat the first.

## Telling people about failures

Core writes every failure message and hands it to `Replies::post_notice`, which posts the text as it is. A plugin never writes its own apology. These cases produce a notice:

- a turn, a reply or a hook behind the request finally failed
- the bot is paused or reached a limit
- a tool waits for approval or for someone to confirm it
- an automation created in the conversation failed or needs attention

`post_notice` may run twice, and it also runs while the bot is paused. When it raises, Core tries again after 10 minutes, one hour, six hours and a day, then emits `bot.notice.failed`.

Every hook that gives up leads to a notice. Declare a hook `silent_failure` when nobody would miss its work, such as a typing indicator, or when another event already reports the failure. To tell someone about something that isn't a failure, take `Dep<dyn Notices>` and call `tell_requester` with the event it concerns, or `tell_home` with that event and the automation's subscription ID.

## Following a request

Everything `EventSink::emit` records carries the event it follows from in `causation_id`, so one query on that column rebuilds what a message led to. Never write to a table without an event, or the chain breaks. Core already records these for every plugin:

| Event | Says |
| --- | --- |
| `bot.turn.requested`, then `.completed`, `.failed` or `.skipped` | Whether the bot answered, and why not |
| `bot.turn.resumed` | That an interrupted or waiting turn continued from its last checkpoint |
| `bot.tool.called` | Which tool ran, whether it writes outside Tanuki, and whether it completed, failed or was refused |
| `bot.approval.requested`, `bot.approval.decided` | Who had to approve or confirm a tool |
| `bot.message.requested` | What the bot said, and where |
| `bot.reply.posted`, `bot.reply.failed` | Whether a message arrived in the conversation it answers |
| `bot.message.failed` | That a message to another channel was lost |
| `bot.notice.requested`, then `.posted` or `.failed` | What a person was told when something went wrong |
| `bot.operation.blocked`, `tanuki.hook.failed` | Which hook stopped, and why |
| `tanuki.hook.recovered` | Which hook failed first and then succeeded, after how many attempts and which error |

A hook that runs without emitting anything leaves no event. While a hook is still retrying, only logs and traces show it.

## Receiving messages from a chat service

- **Credentials.** Make the service an `Integration` when an admin pastes a token for each bot. Core then stores, seals and checks it. Keep your own tables only when the service creates its credentials itself, as Slack does when it installs an app.
- **Webhook.** A plugin has one address, `POST /events/<plugin>`. Put the bot's ID in the query string when each bot needs its own. In `receive`, find the bot with `scope.get::<dyn Bots>()`, call `unsealed` on `dyn ConnectionResolver` and read your plugin's entry with `ActiveConnection::read`.
- **One bot per account.** A connection can be assigned to several bots. When the service allows one receiver per token, refuse the second in a hook on `BotConnectionAssigned`.
- **People.** Return a `VerifiedIdentity` from `initiator` only when the service vouches for the email address. Otherwise let people link their account from the dashboard. `SecretSeal::seal` makes the link's code, and `open` with a maximum age refuses an old one.
- **Visibility.** `memory_actor_id` says who may recall a message later. When a public room becomes private, emit an event that is `VisibilityNarrowed`. It names the prefix that the room's conversation keys share and the actor they now belong to, and plugins that store history move it. Core remembers the prefix, so a message still marked public is treated as private. A plugin that stores its own records by visibility takes `Dep<dyn Visibility>` and calls `settle_actor` before each write, which returns the actor to store. Its hook on `dyn VisibilityNarrowed` calls `narrow` first and then moves the rows it already has. Follow [Memory](../crates/features/memory/src/lib.rs).
- **Teams.** `turn.team_id` names the team that a turn works for and is empty for any other turn. `turn.task_id` names the task, which can take several turns. Take `Dep<dyn Teams>` and call `list_joined` for the teams a bot is on now.
- **Long messages.** `tanuki::chat::split_message` cuts a reply to the service's limit, at line ends where it can.
- **Repeats.** Give each event a key built from the service's message ID.
- **Exposure.** Add the plugin to `ingress.eventPlugins` in the Helm chart. Other public addresses go in `ingress.publicPaths`.

## Doing work for another plugin

A plugin that needs optional work done emits a request event and never learns who does it. The plugin that does the work lists the event in `handles` and declares a hook for it.

```rust
#[async_trait]
impl Plugin for Review {
    fn handles(&self) -> Vec<&'static Kind> {
        vec![WorkflowReviewRequested::kind()]
    }
}

#[hooks]
impl Review {
    #[hook]
    async fn review(&self, request: On<WorkflowReviewRequested>, reviews: Dep<ReviewService>) -> Result {
        reviews.review(&request).await
    }
}
```

The plugin that asks checks `registry.handled(WorkflowReviewRequested::NAME)` when the answer changes what it does, as Workflows does to decide whether a draft has to wait. Registration fails if two plugins handle the same request or if one lists a request without a hook for it.

## Extending workflows

- An event can start a workflow unless it sets `starts_workflows = false`. Turn it off for bookkeeping events.
- A `TurnSource` whose turns are Tanuki's own work, such as workflow steps, returns `true` from `internal`. Their outcomes start nothing and their subscriptions stay out of the workflow list. A plugin that passes a turn's final text on to work of its own, as a workflow does when later steps read it, answers `true` from `Plugin::reads_answer`. That turn doesn't get `send_message`.
- An event that fires on a timer implements `TimedTrigger`. Workflows offers timers when a registered plugin declares one.
- Take the role `Channels` to let a workflow deliver its result to [your channels](#offering-channels), or `IntegrationAction` when the bot's own connection makes the delivery.
- Workflows and Schedules emit `WorkflowReviewRequested` and `TimerReviewRequested` before something a bot wrote goes live. A plugin that lists them in `handles` and hooks them becomes the reviewer, and drafts then wait for it. [Maintenance](../crates/features/maintenance/README.md) is the bundled one.
- When a hook moves to another plugin, list the old owner in `previous_names` so queued work still finds it.
- When you rename a tool, keep its old name in `previous_name = "..."` so a turn that is running or waiting for approval during the upgrade can still call it. Rename the tool in saved permissions with a migration.

## Using the workspace

A bot's files are on [its computer](../crates/features/computers/README.md). A tool marked `requires_workspace` calls `context.files()?.read(path, limit)` and `.write(path, data)`, which use `tanuki::bytes::Bytes`. Paths are relative to the bot's home folder. The first call wakes the computer, which can take a while. Keep the bytes no longer than you need them, because they are held in Core's memory. A failure is a `WorkspaceError`. Bots without a file or shell tool have no computer, and neither has a deployment without a plugin that takes the role `Computers`. Core omits these tools for them. When only some calls of a tool need the workspace, leave the mark out: `context.files()` returns an error that says so.

To put files in place before the model starts, set `PluginTurn::prepare` to a function that receives the workspace. It can return instructions, such as which files could not be saved. When a turn resumes, `prepare` runs again and keeps files that already exist. The [Slack plugin](integrations/slack) saves message attachments this way.

## Tool permissions

Plugin tools start **denied**. A plugin can request access and suggest a default. Only a bot owner can grant access in **Permissions**. The tab reads the same catalog as Core and shows connected integrations. Replacing a connection, changing its credentials or updating the assignment invalidates its grants. Review and grant the tools again after a change.

Tanuki's own tools are listed under `tanuki` and start **allowed**, except those that make and share bots, teams and connections. Bots made from the [Geppetto template](../crates/core/README.md#bot-templates) have these. An owner can change each of them in the same way. No plugin can be named `tanuki`.

### Marking a tool that only reads

Add `read_only` to a tool that changes nothing, in Tanuki or outside, on its method or for all tools of a `#[tools]` block. For an upstream tool call `ToolPermission::read_only()`, and in `TANUKI_MCP_SERVERS` set `"read_only": true`. The [tasks](../crates/core/README.md#delegated-work) that a bot gives itself can use only these tools unless its owner lets them change things. `external_write = false` says less: such a tool may still change rows in Tanuki.

### Waiting for something

A tool that needs something from a person can pause its turn, which survives a restart. Store what it waits for with `context.events.db()`, together with `context.workflow_id`, emit an event that tells the person, and return the error `HookWaiting { topic }`. Core keeps the rows and events of a tool that waits, lets the worker go after two minutes and calls the tool again with the same arguments when the wait is over. The tool then finds its row and returns the outcome.

The wait ends with an event of yours that is a `WaitEnded` and names the same workflow and topic:

```rust
#[event("doors.visit.settled", is(BotEvent, WaitEnded), starts_workflows = false)]
pub struct VisitSettled {
    pub bot_id: Uuid,
    pub visit_id: Uuid,
    pub workflow_id: String,
}

impl WaitEnded for VisitSettled {
    fn workflow_id(&self) -> &str {
        &self.workflow_id
    }

    fn topic(&self) -> String {
        format!("visit:{}", self.visit_id)
    }
}
```

`workflow_id` is empty where nothing can wait, as in a direct call over MCP. Give every wait an end of its own, for example with a `Schedule`, and post a notice when nobody came. A chat in the dashboard shows no notices while a turn waits, so store the text as the turn's activity too, with `update_turn_activity` and `TurnActivity::told`. Delete the row when the turn ends. To link to your tab on the bot's page, ask `registry.bot_tab_path(bot, plugin)`, which a dashboard answers with `RouterHost::bot_tab_path`. [Computers](../crates/features/computers/src/browser/help.rs) waits this way for an owner.

### Confirming a tool

Add `confirm` to a tool that hands out power, such as one that shares access or connects a service.

```rust
#[tool("Give someone access to a folder.", confirm)]
```

Each call then waits until a person confirms that tool with those exact arguments, once and within an hour. Anyone who took part in the turn may confirm it, and so may an owner of the bot. An owner who allows the tool doesn't remove this step. An owner who chooses **Ask for approval** takes the decision for themselves, and then only an owner can approve. The notice in the conversation says who can decide and links to the bot's page when `TANUKI_PUBLIC_URL` is set. A dashboard tells Core where that page is with `RouterHost::approvals_path`. `GET /bots/{name}/approvals` lists for each person only what they may decide.

### Running tools that aren't known in advance

A service may offer one general tool that runs any of thousands of others. Allowing that tool must not allow everything behind it, so add `resolves` with a method that finds the real call.

```rust
#[tool("Run one tool of a connected app.", input = ToolRun, resolves = resolve_run)]
async fn example_run_tool(&self, run: ResolvedRun) -> Result<ToolRunDetail> { ... }

async fn resolve_run(&self, context: &ToolContext, run: ToolRun) -> Result<ResolvedCall> {
    let tool = self.find(&run.tool).await?;
    ResolvedCall::new(tool.permission(), &ResolvedRun::new(tool, run))
}
```

The model sees the schema of `input`. Core first checks the general tool, then checks the permission that `resolve_run` returns, which has to belong to the same plugin. The stricter answer wins. The approval, the limits and the `bot.tool.called` event use the resolved permission and arguments, and the tool method receives exactly those. Core resolves the call again after an approval and stops when the result changed. Put everything the call depends on in the resolved arguments, such as the account. Find it out from the service, never from what the model says about the tool.

- **`Plugin::open_permission`** describes a permission that isn't in `permissions()`, so an owner can set a rule for it. Its name starts with the plugin's name and a dot, as in `example.notes.CREATE_NOTE`. Return `None` for a name that nobody may allow.
- **`ToolPermission::group`** names a broader permission that decides while the tool has no rule of its own, such as `example.notes.write`. Its second argument is the most lenient decision the group may give. Use `Decision::Approval` for a tool whose effect you don't know. The limits of a group hold for all its tools, also for those with their own rule.

`DELETE /bots/{name}/permissions/{tool}` removes a rule, so the tool follows its group again. An owner who approves a call can allow the tool from then on by sending `"always": true` with the approval. The [Composio plugin](integrations/composio) uses all of this.

Core checks the registered plugin and tool, bot grant, current connection version, participant role, argument limits and any resource scope before dispatch. A managed turn can wait for approval. Core repeats the checks and compares the final arguments with the approved request before execution. [Direct MCP clients](../crates/core/README.md#direct-mcp-clients) need an additional explicit client grant. Direct clients and automatic workflow deliveries cannot use tools that someone has to approve or confirm.

Owners can require exact string values or a prefix on any top-level text argument under **Limits**. All limits must match. The API exposes the catalog at `GET /bots/{name}/permissions`, and `PATCH` there takes `{"decisions": {"<tool>": "allow"}}` to decide many tools at once without touching their limits. For example, send this body to `PUT /bots/{name}/permissions/example_list_issues` to allow the tool for one repository.

```json
{"decision":"allow","constraints":[{"argument":"repo","values":["frontend"]}]}
```

Omitting `constraints` preserves existing limits. An empty list clears the owner's limits. Deployment and connection restrictions still apply.

## Third-party MCP integrations

Run code you don't trust outside Core. An admin adds an HTTPS endpoint and picks its tools under **Settings → General** in the dashboard. To keep them in files instead, or to set constraints on arguments, list endpoints and their tool declarations in `mcp.json` in [your own folder](../examples/folder/README.md#skills-and-mcp-servers), or as the same JSON in `TANUKI_MCP_SERVERS`. Use a unique plugin name and upstream tool names without the server prefix.

```json
[
  {
    "name": "example",
    "url": "https://tools.example.org/mcp",
    "tools": [
      {"name": "list_issues", "description": "List repository issues", "default": "approval"}
    ]
  }
]
```

An admin creates a named connection with a scoped bearer `token` and an `audience` equal to the configured endpoint URL, then assigns it to a bot. Core exposes `example_list_issues` only after the owner grants it and upstream discovery confirms it exists. Core treats every third-party tool as an external write for recovery. Tool descriptions and suggested defaults confer no authority.

The server receives its own connection token and forwarded arguments. It controls what happens downstream. Restrict its credential at the provider and isolate its network and filesystem. Only trust an endpoint with data and credentials intended for it. Native worker tools and independently configured MCP clients operate outside this gateway.

## Declaring upstream tools

A local tool publishes its own declaration through `permissions()`. Use `ToolPermission` for upstream names and add the matching servers with `PluginTurn::server`. The gateway discovers their schemas over Streamable HTTP. It cuts a description after 4,000 characters and leaves out a tool whose schema is larger than 64 KiB. Duplicate tool names are rejected.

Use `PluginTurn::require` to supply schemas, fixed arguments, allowed values, resource lookups, subscription requirements and event receipts. A subscription requirement is met in the conversation the turn came from, or by a subscription whose filter names the exact group and target. A subscription without a channel doesn't cover any other channel. The plugin supplies provider facts such as an issue's immutable ID and project. Core evaluates the requirements against the owner's grant and the current request. A receipt converts a successful result into a domain event in the tool transaction.

## Integration audit

Prefer the official MCP tool when the upstream identity, scope and result fit. Use the provider API when Tanuki needs additional checks, delivery guarantees or events.

| Integration | What the gateway handles or could replace | What stays in Tanuki |
| --- | --- | --- |
| [GitHub](https://github.com/github/github-mcp-server) | Reads, comments, branches, pull requests and reviews use the official server. | App authentication, event receipts and an [atomic GraphQL commit](integrations/github/README.md) with expected head and deletions. |
| [Linear](https://linear.app/docs/mcp) | Declared reads use the read-only server. | Write checks for teams and shared connections, bot attribution and delivery receipts. |
| [Composio](https://docs.composio.dev/docs/composio-connect) | One server offers search and a general tool that runs any other. | Finding the real app and tool of each call, the owner's rules, one tool per call and sign-in links. |
| [Datadog](https://docs.datadoghq.com/mcp_server/) | Log and trace searches overlap. Verify [authentication](https://docs.datadoghq.com/mcp_server/setup/) and service filtering before switching. | Bounded summaries scoped to configured services and workflow simulation. |
| [Sentry](https://github.com/getsentry/toolkit/blob/main/plugins/sentry-mcp/agents/sentry-mcp.md) | Issue queries and notes overlap. An issue ID alone does not prove project access. | Resolve project membership, receive webhooks and emit write events. |
| [Slack](https://docs.slack.dev/ai/slack-mcp-server/) | Posting messages and sharing files overlap. | Per-bot app identity, signed ingress, thread routing and durable delivery. |
| [Google Drive](https://developers.google.com/workspace/guides/mcp-server-tools) | File operations overlap. Check service-account support and shared drive scope before switching. | Drive restrictions, watches, change events and document processing. |
| [AWS](https://docs.aws.amazon.com/agent-toolkit/latest/userguide/mcp-server.html) | An IAM-authenticated server could provide API operations. The existing plugin only assumes roles. | Role selection and credential lifetime. Remote shells receive no STS credentials from Core. |

Automation, memory and skills operate on Tanuki state. None of these plugins supplies an upstream MCP server.
