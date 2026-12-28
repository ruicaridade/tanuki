# Features

Tanuki's own features are crates that Core always links. They follow the same rules as a [plugin](../../plugins/README.md), and Core names none of them. But they share its process and its database transaction, through the [`tanuki`](../tanuki) crate. That API is internal. Anything else is a plugin, which runs as a program of its own.

## A feature in one file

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

Copy [Memory](memory) for tools, storage and a dashboard page, and the [pager example](../testing/examples/pager.rs) for anything that replies.

## Setting up the crate

1. Create `crates/features/<name>` with a `Cargo.toml` like [Memory's](memory/Cargo.toml). The crate is named `tanuki-<name>`. The workspace picks it up. `#[schema]` needs `garde` listed next to `tanuki`.
2. Add it to `crates/server/Cargo.toml` and to its `main.rs`, so the binary links it.
3. Keep one file per concern: `schema.rs`, `events.rs`, `errors.rs`, `models.rs`, `queries.rs`, `service.rs`, `tools.rs`, `routes.rs`. Leave out what you don't need. `lib.rs` holds the plugin itself and reads as its summary.
4. Put templates in `prompts/`, skills in `skills/<name>/`, dashboard pages in `dashboard/` and SQL in `migrations/`.

## Reporting its health

A feature that depends on something outside Core takes the role `HealthSource`, and the [System page](../core/README.md#system-status) lists it. `part` names it and `health` returns `PartHealth::working()`, `not_working(reason, next_step)` or `not_set_up(next_step)`, with `.since(...)` when the time is known. The texts are fixed, so they can't carry an address or a secret, and Core logs any error you return. Check only, and never start anything. [Computers](computers/src/lib.rs) is an example.

## Trying it out

[`Rehearsal`](../testing/src/rehearsal.rs) starts Core in one process with a new database, a scripted model and an admin. The [pager example](../testing/examples/pager.rs) is a complete chat plugin that uses it to show an answered, a failed and a refused message:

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
| `Dep<dyn Bots>` | One of [Core's services](../tanuki/src/services.rs) |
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

Export the pages from `dashboard/index.tsx`. A feature that lets people talk to bots somewhere else exports a `channel` instead of a page, and its component becomes a section of the shared **Channels** page. `cargo xtask dashboard` compiles them into the dashboard, which shows them while the feature is enabled. The [dashboard's README](dashboard/README.md#extend-the-dashboard) has an example. The feature works without a dashboard. Keep authorization on its own routes.

## Signing people in

A plugin that recognises people takes the role `IdentitySource` and returns a `VerifiedIdentity` from `identify`. For sign-in in the browser, name the route that describes it in `browser_sign_in`. If the browser has to call your provider, return those addresses from `browser_addresses`. The dashboard's page can connect only to Tanuki and to the origins of those addresses. [OpenID Connect](auth/README.md#openid-connect) does both.

## Dispatching turns

A `Runtime` dispatches turns. Its models are the ones it returns from `models` and the ones offered to `Models::offer` under its name while Core runs, each filtered by `allows_offer`. Core stores the offers. Admins [create models](../core/README.md#models) from them, and the model catalog resolves each bot's model to a registered runtime. Workers in that runtime claim compatible turns. Override `drain` to finish running turns before Core shuts down. The [worker](../worker/README.md) owns the agent loop, and [model providers](../../plugins/README.md#adding-a-model-provider) own model clients.

Core gathers instructions, skills and authorized tools. Workers receive skills with the assignment and reach tools over MCP. Isolated turns omit conversation history, steering and tools. They can request structured output.

Core stores the returned state with its runtime name and harness type. Start a new session to switch runtimes.

## Replying to events

A bot speaks by calling Core's `send_message` tool. Everything else it writes in a conversation is private, and a turn that sends nothing stays quiet. A turn can send several messages, and each one is an event that a plugin posts, in order, even while the turn is still running.

A plugin whose events can carry a reply takes the roles `Observer` and `ReplyChannel`. Set `Origin` to the event that starts a conversation and return your `Replies` from `replies`. The role declares the hooks, loads the origin event and calls the matching method:

- `post_message` posts one message: `message.text`, `message.files` or both. It runs once per message, so make one write in it. Record `message.speaker_user_id` as the person behind the message, never the turn's initiator.
- `end_turn` runs when the turn has completed, after its messages. Use it to clear a typing sign.
- `post_notice` posts what Core has to say when something fails or an answer is missing.
- `refuse_access` and `mark_hop_limit` explain why a bot doesn't answer. Return `true` from `refuse_access` when it told the person, so the event log says so.

Set `reply_receipt` only when workflows need a result from the posted message. A subscription to any other event must use `delivery: none`, so an answer can never disappear.

Set `addressed` on the `TurnInput` when a person spoke to the bot itself, as in a private message or a mention. The bot ends such a turn by setting `end_turn` on its last message, or by calling `send_message` with nothing but `end_turn` to stay quiet. When it does neither, Core reminds it once. If that brings no answer either, Core posts a notice, so nobody waits for an answer that never comes.

Use the role to send an answer somewhere else. A plugin that shows answers from Tanuki's own events doesn't need it. [Chat](chat) reads each answer from the event log and only tracks the status of its threads.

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

`target_hint` from `ActionInfo` describes a target to people who set up a workflow, and to a bot that gave a wrong one. A program gives it in [`chat`](../../plugins/README.md#chatting).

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

Everything `EventSink::emit` records carries the event it follows from. Never write to a table without an event, or the chain breaks. The [plugin guide](../../plugins/README.md#following-a-request) lists what Core records.

A hook that runs without emitting anything leaves no event. While a hook is still retrying, only logs and traces show it.

## Receiving messages from a chat service

- **Credentials.** Make the service an `Integration` when an admin pastes a token for each bot. Core then stores, seals and checks it. Keep your own tables only when the service creates its credentials itself, as Slack does when it installs an app.
- **Webhook.** A plugin has one address, `POST /events/<plugin>`. Put the bot's ID in the query string when each bot needs its own. In `receive`, find the bot with `scope.get::<dyn Bots>()`, call `unsealed` on `dyn ConnectionResolver` and read your plugin's entry with `ActiveConnection::read`.
- **One bot per account.** A connection can be assigned to several bots. When the service allows one receiver per token, refuse the second in a hook on `BotConnectionAssigned`.
- **People.** Return a `VerifiedIdentity` from `initiator` only when the service vouches for the email address. Otherwise let people link their account from the dashboard. `SecretSeal::seal` makes the link's code, and `open` with a maximum age refuses an old one.
- **Visibility.** `memory_actor_id` says who may recall a message later. When a public room becomes private, emit an event that is `VisibilityNarrowed`. It names the prefix that the room's conversation keys share and the actor they now belong to, and plugins that store history move it. Core remembers the prefix, so a message still marked public is treated as private. A plugin that stores its own records by visibility takes `Dep<dyn Visibility>` and calls `settle_actor` before each write, which returns the actor to store. Its hook on `dyn VisibilityNarrowed` calls `narrow` first and then moves the rows it already has. Follow [Memory](memory/src/lib.rs).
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
- Workflows and Schedules emit `WorkflowReviewRequested` and `TimerReviewRequested` before something a bot wrote goes live. A plugin that lists them in `handles` and hooks them becomes the reviewer, and drafts then wait for it. [Maintenance](maintenance/README.md) is the bundled one.
- When a hook moves to another plugin, list the old owner in `previous_names` so queued work still finds it.
- When you rename a tool, keep its old name in `previous_name = "..."` so a turn that is running or waiting for approval during the upgrade can still call it. Rename the tool in saved permissions with a migration.

## Using the workspace

A bot's files are on [its computer](computers/README.md). A tool marked `requires_workspace` calls `context.files()?.read(path, limit)` and `.write(path, data)`, which use `tanuki::bytes::Bytes`. Paths are relative to the bot's home folder. The first call wakes the computer, which can take a while. Keep the bytes no longer than you need them, because they are held in Core's memory. A failure is a `WorkspaceError`. Bots without a file or shell tool have no computer, and neither has a deployment without a plugin that takes the role `Computers`. Core omits these tools for them. When only some calls of a tool need the workspace, leave the mark out: `context.files()` returns an error that says so.

To put files in place before the model starts, set `PluginTurn::prepare` to a function that receives the workspace. It can return instructions, such as which files could not be saved. When a turn resumes, `prepare` runs again and keeps files that already exist. The [Slack plugin](../../plugins/integrations/slack) saves message attachments this way.

## Tool permissions

[Tool permissions](../../plugins/README.md#tool-permissions) work as in a program. In Rust, `read_only`, `confirm` and `external_write = false` are arguments of `#[tool]`, or of `#[tools]` for the whole block.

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

`workflow_id` is empty where nothing can wait, as in a direct call over MCP. Give every wait an end of its own, for example with a `Schedule`, and post a notice when nobody came. A chat in the dashboard shows no notices while a turn waits, so store the text as the turn's activity too, with `update_turn_activity` and `TurnActivity::told`. Delete the row when the turn ends. To link to your tab on the bot's page, ask `registry.bot_tab_path(bot, plugin)`, which a dashboard answers with `RouterHost::bot_tab_path`. [Computers](computers/src/browser/help.rs) waits this way for an owner.

### Running tools that aren't known in advance

```rust
#[tool("Run one tool of a connected app.", input = ToolRun, resolves = resolve_run)]
async fn example_run_tool(&self, run: ResolvedRun) -> Result<ToolRunDetail> { ... }

async fn resolve_run(&self, context: &ToolContext, run: ToolRun) -> Result<ResolvedCall> {
    let tool = self.find(&run.tool).await?;
    ResolvedCall::new(tool.permission(), &ResolvedRun::new(tool, run))
}
```

The model sees the schema of `input`. `Plugin::open_permission` describes a permission that isn't in `permissions()`, and `ToolPermission::group` names the broader one that decides while it has no rule. The [plugin guide](../../plugins/README.md#running-tools-that-arent-known-in-advance) says what Core does with them.

## Declaring upstream tools

A local tool publishes its own declaration through `permissions()`. Use `ToolPermission` for upstream names and add the matching servers with `PluginTurn::server`. The gateway discovers their schemas over Streamable HTTP. It cuts a description after 4,000 characters and leaves out a tool whose schema is larger than 64 KiB. Duplicate tool names are rejected.

Use `PluginTurn::require` to supply schemas, fixed arguments, allowed values, resource lookups, subscription requirements and event receipts. A subscription requirement is met in the conversation the turn came from, or by a subscription whose filter names the exact group and target. A subscription without a channel doesn't cover any other channel. The plugin supplies provider facts such as an issue's immutable ID and project. Core evaluates the requirements against the owner's grant and the current request. A receipt converts a successful result into a domain event in the tool transaction.
