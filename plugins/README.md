# Plugins

A plugin is a program of its own, in any language, that Tanuki runs next to Core. Enable the ones you want by name, as in `TANUKI_PLUGINS=chat,slack`. To write one, start with [a plugin in one file](#a-plugin-in-one-file).

| Category | Plugins |
| --- | --- |
| `models` | [Amazon Bedrock](models/bedrock/README.md), [Claude Code](models/claude_code/README.md), [Codex](models/codex/README.md) and [OpenAI-compatible services](models/openai_compatible/README.md). [Model providers](#adding-a-model-provider) aren't programs but crates in the worker |
| `integrations` | [Composio](integrations/composio/README.md), [Datadog](integrations/datadog/README.md), [GitHub](integrations/github/README.md), [Google Drive](integrations/google_drive/README.md), [iMessage](integrations/imessage/README.md), [Linear](integrations/linear/README.md), [Sentry](integrations/sentry/README.md), [Slack](integrations/slack/README.md), [Telegram](integrations/telegram/README.md) |

Tanuki's own features are enabled by name too, but they are part of Core and [built differently](../crates/features/README.md): [Activity](../crates/features/activity/README.md), [Agent access](../crates/features/agent_access/README.md), [Archive](../crates/features/archive/README.md), [Chat](../crates/features/chat/README.md), [Computers](../crates/features/computers/README.md), [Dashboard](../crates/features/dashboard/README.md), [Maintenance](../crates/features/maintenance/README.md), [Memory](../crates/features/memory/README.md), [Outcomes](../crates/features/outcomes/README.md), [Schedules](../crates/features/schedules/README.md), [signing in](../crates/features/auth/README.md), [Skill packages](../crates/features/skill_packages/README.md), [worker pools](../crates/features/remote/README.md) and [Workflows](../crates/features/workflows/README.md).

## A plugin in one file

A plugin is a folder with a `plugin.json` and a program that serves its tools over MCP. Put yours in `plugins/<name>/` of [your own folder](../examples/folder/README.md#plugins). It needs no build.

```json
{
  "name": "dice",
  "description": "Rolls dice for a bot",
  "run": ["uv", "run", "--script", "main.py"],
  "tools": [{ "name": "roll_dice", "description": "Roll dice and add them up.", "read_only": true }]
}
```

Copy the one closest to yours.

| To build | Copy |
| --- | --- |
| Tools | [`dice`](../examples/folder/plugins/dice), in Python |
| Storage, a route and a dashboard page | [`notes`](../examples/folder/plugins/notes), in Python |
| A connected service | [Datadog](integrations/datadog), in Rust. [Linear](integrations/linear) adds writes, events and an upstream MCP server |
| A chat service or anything that replies | [Telegram](integrations/telegram), in Rust. It also [listens](#listening) |
| A model provider | [`parrot`](../examples/parrot), [Bedrock](models/bedrock), or [Codex](models/codex) for one that drives a program |

## The manifest

| Field | Meaning |
| --- | --- |
| `run` | The command, started in the plugin's folder. The image has Python, `uv` and Node.js |
| `tools` | Every tool a bot can be granted. `read_only`, `confirm` and `external_write` work as in [Tool permissions](#tool-permissions), `requires_workspace` is for a tool that reads or writes [files on the bot's computer](#asking-core). `server` marks a tool of an upstream MCP server, named as `<server>_<tool>`. `result_schema` describes the answer of a read-only tool, so workflows can be tested without calling it |
| `connection` | JSON Schemas for `credential`, `settings` and `bot_settings`, which become the forms in the dashboard. `checkable` calls `/check` before a connection is saved. A change to a field in `credential_bound_fields` asks for the credential again |
| `events` | [The events the plugin emits](#events-and-hooks) |
| `hooks`, `schedules` | [Work it does when something happens](#events-and-hooks), or at set times |
| `webhook`, `routes` | [What it serves over HTTP](#webhooks-and-routes) |
| `listens` | `true` for a plugin that [listens to its service](#listening), so it needs no public address |
| `action` | Lets a workflow deliver its result here: `label`, `title_label`, `target_hint`, the `tool` that writes and the event that is its `receipt` |
| `external_delivery` | `true` lets a workflow that the plugin's events start deliver to other services |
| `chat` | [Answers and channels](#chatting) |
| `database` | `true` for [tables of its own](#storing-data) |
| `environment` | The variables the program reads. Each starts with `TANUKI_<NAME>_`, such as `TANUKI_DICE_SIDES`. Set them on Core, which passes them on. The program sees no others of Tanuki's |
| `open_permissions` | [Permissions with names that aren't known in advance](#running-tools-that-arent-known-in-advance), as `{ "pattern", "except", "description", "external_write", "read_only", "group" }`. A named group in the pattern fills `{name}` in the description and the group |

Skills go in `skills/<name>/SKILL.md` next to it. With a `connection`, only bots that have one see them.

## The requests

One program, the plugin host, runs all plugins. It starts a plugin at its first call, starts it again if it ends or its settings change, and stops it after an hour without an open request. Nothing in its memory lasts, and neither does a background task. To wait for something outside, [listen](#listening). The plugin listens on `127.0.0.1` at `PORT` and answers these requests. Only `/mcp` is required, and a 404 means that the plugin doesn't offer the rest.

| Path | Asked | Answers |
| --- | --- | --- |
| `/mcp` | MCP over Streamable HTTP, without sessions | The tools. A result can be an image |
| `POST /turn` | Before a turn, with the context | `instructions` for the bot, the names of the `tools` it gets this turn, and upstream `servers` with `name`, `url` and `read_prefixes` |
| `POST /check` | `credential` and `settings` | `{}` when they work |
| `POST /token` | `context`, the `server`, and in `refused` the last token if the server refused it | The `token` for an upstream server |
| `POST /deliver` | `context` without the credential, `target`, `text` and `title` | The `arguments` for the tool of `action`, or none when the bot may not write there |
| `POST /listen`, `/listen/renew`, `/listen/confirm` | With `listens`: [one request that stays open](#listening), and what Core says about it | A stream of events, then `{}` |
| `POST /resolve` | `context`, `tool` and `arguments`, for a tool with `resolves` | `resolved` with the `permission` and `arguments` of the real call, as in [Running tools that aren't known in advance](#running-tools-that-arent-known-in-advance) |

The context is `bot`, `connection` with its credential and settings, the `origin` event the turn answers, `speaker_user_id` and `participants`, and `operation_id`, which stays the same when a call is retried. A tool that checks people checks every one of `participants`. It refuses an empty list and the nil UUID, which stands for someone Tanuki doesn't know. A tool call carries the context in `_meta["tanuki/context"]`. A tool returns its events in `_meta["tanuki/events"]`, and Core stores them in the same transaction as the result. A failure is `{ "message", "permanent", "unwritten" }`, in `_meta["tanuki/failure"]` of a tool's error or as the body of any other status than 200. `unwritten` promises that the service did nothing, so Core may try again.

The plugin itself enforces what its settings allow, on every call. In Rust, [`tanuki-plugin`](../crates/plugin/src) does the wire format: implement `Plugin` and call `serve`. `parse` reads and checks settings, and `render` fills in a prompt template. The [messages](../crates/protocol/src/plugin.rs) list every field.

## Events and hooks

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
| `conversational` | Bots can be subscribed to it, and it [carries a conversation](#chatting) |
| `personal` | Only the person in `user_id` may start workflows from it |
| `activity` | [Activity](../crates/features/activity/README.md) lists it |
| `signal` | Reported by a connected service, with a `message` and the `binding` it came through. Workflows act on it while that connection is assigned |
| `reaction` | A person's reaction to an answer, with `bot_id`, `request_id`, `actor_id`, `emoji` and `added` |
| `narrows` | A conversation became private: `conversation_prefix` and `memory_actor_id`, as templates |
| `needs` | A name from `environment`. The event isn't offered while it is unset |

A hook can name the plugin's own events and [Core's](#following-a-request). A schedule arrives as `schedule.fired`. `when` compares fields of the event, as in `{ "credential_changed": true }`, and a list means any of its values. `partition` is a template over the fields. `external_write` marks one that [writes to an outside service](#writing-to-an-outside-service), and `silent_failure` one whose failure [nobody has to hear about](#telling-people-about-failures).

`POST /hook` gets `hook`, `event`, `operation_id`, `attempt` and `final_attempt`, and answers `{ "events": [] }`. Each event is `{ "type", "key", "data" }`, and can have `occurred_at`, `delay_seconds`, `bot_id`, `connection_id`, `subscription_ids`, which limits who it reaches, and `result` for a workflow that waits for it. The program commits its own work before it answers. When the answer is lost, Core calls again with the same `operation_id`, so make the work safe to repeat and give events a `key`.

## Webhooks and routes

With `"webhook": true`, `POST /events/<name>` reaches the program as `POST /receive`, with every header and the raw body in `body_base64`. Check the signature there. The answer is `{ "status", "headers", "body_base64", "events" }`.

```json
"routes": [{ "method": "GET", "path": "/bots/{name}/rolls", "access": ["usable_bot"], "dashboard": true }]
```

A route answers at `/plugins/<name><path>`, and with `dashboard` for the dashboard too. Core checks `access` before it calls `POST /request`, and passes `user`, `bot` and `parameters`. All of the list must hold: `user`, `admin`, `usable_bot`, `editable_bot`, `owned_bot` or `public`. A `public` route returns nothing worth reading. The program checks everything else, and can answer with events too.

## Listening

Some services hand out events to whoever asks, by long polling or over a WebSocket that the plugin opens. With `"listens": true`, Core keeps one request open to the plugin for as long as the plugin is enabled, and the plugin sends the events back on it. In Rust, implement `listen`:

```rust
async fn listen(&self, listener: Listener) -> Result {
    let mut offset = 0;

    loop {
        let updates = self.service.updates_after(offset).await?;
        let Some(last) = updates.last().map(|update| update.id) else {
            continue;
        };

        listener.deliver_or_skip(updates.into_iter().map(read_update).collect()).await?;
        offset = last;
    }
}
```

`deliver_or_skip` returns once Core has stored the events. It logs and returns those that Core can never store, so that one of them doesn't hold up the others. Only then tell the service that they arrived. After an error, tell it nothing, so that it sends them again. When a service sends nothing twice, store what arrives in [tables of your own](#storing-data) first and delete it afterwards. `deliver` stores a batch completely or not at all.

- **Keys.** Every event needs a `key`, because it can arrive twice. It starts with the event's type and a colon, as in `pager.message.received:<bot or account>:<message>`. All plugins and bots share one list of keys, and Core ignores an event whose key it already has. So put the bot or the account in it, or a message that two bots receive reaches only the first.
- **Size.** A batch holds up to 100 events and 1 MiB, and a key 2,000 bytes. `deliver` can run for several batches at once, and waits while eight are unconfirmed. Core stores them one after another.
- **Refusals.** A `permanent` failure means that Core can't store the batch, as when an event isn't in the manifest. The same batch would fail again. `deliver_or_skip` then delivers its events one by one. In another language do the same, and acknowledge the one that is refused, or it holds up everything after it.
- **Ending.** Core drops `listen` when the request ends, as in a restart, and calls it again. Two never run at once. Hold a connection inside the future, or in a `JoinSet` that it owns, so that it ends too. A task from `tokio::spawn` would go on.
- **Errors.** Return an error only when nothing can be received. Core tries again after a second, then ever later, up to a minute. When one of several connections fails, keep the others and try that one again yourself.
- **Asking Core.** `listener.core()` is [`Core`](#asking-core) with a fresh token. Call it each time instead of keeping it.
- **Changes.** The plugin's [hooks](#events-and-hooks) run in the same program. Declare them on `connection.updated`, `connection.deleted`, `bot.connection.assigned` and `bot.connection.unassigned`, and wake `listen` through a field of the plugin, such as a `tokio::sync::Notify`. While a new Tanuki replaces an old one, a hook can reach the other one's program, so list the connections again every few minutes too. Without a connection, wait instead of returning.

The dashboard's **System** page shows since when a plugin is connected, or that it isn't. The table `plugin_listeners` also has its last error.

All plugins run in one container as one user, so they trust each other. Another plugin there could take over a listener, read what arrives and send events in its name. Install only plugins you trust with every service.

In another language, answer `POST /listen` with status 200 and one JSON object per line. The request holds a `listener_id` and [`core`](#asking-core).

| Line | Means |
| --- | --- |
| `{ "type": "alive" }` | The program still listens. Send it at once and every 15 seconds. After 45 seconds without a line, Core ends the request |
| `{ "type": "batch", "id": 1, "events": [] }` | Events as a hook returns them. Count `id` up within one request |
| `{ "type": "failed", "failure": { "message": "…" } }` | It can't listen, and why. End the answer after it |

Core sends two short requests back, each with the `listener_id`. Answer them with `{}`, or with a failure when that request has ended.

- `POST /listen/confirm` holds the `batch_id` and is sent after the events were stored. `refused` holds a failure instead when they weren't.
- `POST /listen/renew` comes every 15 seconds with a new `core`. Stop listening after 45 seconds without either of the two, because another Tanuki may have taken over.

## Dashboard pages

Put the built files in `pages/` next to `plugin.json`, with a `manifest.json` that lists them. The dashboard loads them while the plugin is enabled. [`notes`](../examples/folder/plugins/notes/pages) adds a tab to the bot's profile with one JavaScript file and no build:

```json
{ "sdk": 1, "entry": "index.js", "files": ["index.js"] }
```

For more than that, write TypeScript and build it with the [dashboard SDK](../crates/features/dashboard/web/sdk/README.md), which writes the manifest too. All files lie directly in `pages/` and take up to 16 MB together. A page calls the plugin's own [routes](#webhooks-and-routes), and they decide who may see what.

A page runs with the rights of the person who looks at it. So `pages/` is part of what you trust when you install a plugin.

A bundled plugin exports its pages from `dashboard/index.tsx` instead, and `cargo xtask dashboard` compiles them [into the dashboard](../crates/features/dashboard/README.md#extend-the-dashboard).

## Chatting

`chat` makes a plugin somewhere people talk to bots. [How answers](#how-answers-reach-people) and [channels](#channels) work follows below.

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
| `POST /conversation` | Gives the conversation of an event stored before it had one. Needed only for a plugin that [was once a crate](#from-a-crate-to-a-program) |
| `POST /reply` | One `step`: `post_message`, `end_turn`, `post_notice`, `mark_hop_limit` or `refuse_access` |
| `POST /channels/list`, `/describe`, `/open`, `/post` | The channels. `open` answers the `target` in its normal form, `arguments` and `requirements` |
| `POST /subscription` | With `subscription_check`: `refused` says why a bot can't subscribe |
| `POST /related` | With `related_events`: the event that this one belongs to |

Declare no hooks for these. A call that was lost after it was sent counts as posted, so nobody gets a message twice.

## How answers reach people

A bot speaks by calling Core's `send_message` tool. Everything else it writes in a conversation is private, and a turn that sends nothing stays quiet. A turn can send several messages, and Core passes each one to `/reply`, in order, even while the turn is still running.

- `post_message` posts one message, with text, files or both. It runs once per message, so make one write in it. Record its `speaker_user_id` as the person behind the message, never the turn's initiator.
- `end_turn` comes when the turn has completed, after its messages. Use it to clear a typing sign.
- `post_notice` posts what Core has to say when something fails or an answer is missing.
- `refuse_access` and `mark_hop_limit` explain why a bot doesn't answer.

Set `addressed` in `/compose` when a person spoke to the bot itself, as in a private message or a mention. The bot ends such a turn by setting `end_turn` on its last message, or by calling `send_message` with nothing but `end_turn` to stay quiet. When it does neither, Core reminds it once. If that brings no answer either, Core posts a notice, so nobody waits for an answer that never comes.

## Channels

Declare `channels` when bots should be able to write in places other than the conversation they answer. Bots then reach those places with `send_message` and its `channel`, and workflows can deliver there. Don't add a send tool of your own.

A channel's address is `<plugin>:<target>`. You define the target, and Core and the bot copy it without reading it.

- The permissions start denied, and owners grant them. They cover writing elsewhere and sharing files. Answering with text needs none. Core checks the limits before anything is posted.
- `/channels/list` gives the channels a bot can use, each with a label that a person would recognise. Core shows a private one only to turns that belong to it, so set `memory_actor_id` as your messages do and treat a channel as private when you don't know.
- `/channels/describe` gives the same details for one target. Core uses the label when it tells people that a message there got lost.
- `/channels/open` reads a target that a bot or a workflow gave, and answers nothing when it isn't one. Core checks the arguments against the owner's rules, and the requirements, on each call and again after an approval. A bot gets the same answer for a target you refuse and for one that its permissions refuse, so it can't find out which channels exist.
- `/channels/post` posts one message, once. When it fails, Core tells the conversation that asked.

Core keeps the files of a message until it is posted, for up to 7 days. Read them with `files/read`, one at a time.

## Connecting a chat service

- **Credentials.** Declare a `connection` when an admin pastes a token for each bot. Core then stores, seals and checks it. Keep your own tables only when the service creates its credentials itself, as Slack does when it installs an app, and seal those with `secrets/seal`.
- **Receiving.** [Listen](#listening) when the service offers long polling or a WebSocket, because that works without a public address. Otherwise take a webhook. A plugin has one address, `POST /events/<name>`. Put the bot's ID in the query string when each bot needs its own.
- **One bot per account.** A connection can be assigned to several bots. When the service allows one receiver per token, refuse the second in a hook on `bot.connection.assigned`.
- **People.** Answer `/initiator` with an email address only when the service vouches for it. Otherwise let people link their account from the dashboard.
- **Visibility.** `memory_actor_id` says who may recall a message later. When a public room becomes private, emit an event that `narrows`.
- **Repeats.** Give each event a key built from the service's message ID.
- **Exposure.** With a webhook, add the plugin to `ingress.eventPlugins` in the Helm chart. Other public addresses go in `ingress.publicPaths`.

## Storing data

With `"database": true` the program gets `DATABASE_URL`, a login of its own that reaches only its schema `plugin_<name>`. Put numbered SQL files in `migrations/` next to `plugin.json` and name tables without a schema. `tanuki migrate` creates the login and applies the files, and the startup probe fails while one is missing. In Rust, the feature `database` of `tanuki-plugin` has `database()`, and `cargo xtask prepare` covers the queries.

Core needs `TANUKI_SECRET_KEY`, from which it derives the passwords, and [a login that may create others](../crates/core/README.md#plugins-with-data-of-their-own).

## Asking Core

Each request holds `core`: a `url`, a `token` for the time of the call, which a [listener](#listening) gets again and again, the `public_url` people use, and `turn_timeout_seconds`. In a tool call it is in the context. Send `POST <url>/plugin-api/<question>` with the token as a bearer token and a JSON body. In Rust it is `Core`.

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

## Writing to an outside service

A tool or hook that posts, comments or creates something outside Tanuki is an `external_write`. Core runs it once. If it fails, Core assumes that the write may have happened and never repeats it, so nobody sees the same comment twice.

Tell Core when you know better. A failure with `unwritten` promises that the service did nothing, and Core tries again with growing delays. Add `permanent` when trying again can't help. A failed connection or a rate limit is `unwritten`. A timeout or a server error isn't, because the request may have arrived. Make only one write per hook, or an error in the second would repeat the first.

## Telling people about failures

Core writes every failure message and hands it to the plugin as `post_notice`, which posts the text as it is. A plugin never writes its own apology. These cases produce a notice:

- a turn, a reply or a hook behind the request finally failed
- the bot is paused or reached a limit
- a tool waits for approval or for someone to confirm it
- an automation created in the conversation failed or needs attention

`post_notice` may run twice, and it also runs while the bot is paused. When it fails, Core tries again after 10 minutes, one hour, six hours and a day, then emits `bot.notice.failed`.

Every hook that gives up leads to a notice. Declare a hook `silent_failure` when nobody would miss its work, such as a typing indicator, or when another event already reports the failure. To tell someone about something that isn't a failure, ask `notices/tell-requester`.

## Following a request

Every event carries the one it follows from in `causation_id`, so one query on that column rebuilds what a message led to. Core records these for every plugin:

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

## Tool permissions

Plugin tools start **denied**. A plugin can request access and suggest a default. Only a bot owner can grant access in **Permissions**. The tab reads the same catalog as Core and shows connected integrations. Replacing a connection, changing its credentials or updating the assignment invalidates its grants. Review and grant the tools again after a change.

Tanuki's own tools are listed under `tanuki` and start **allowed**, except those that make and share bots, teams and connections. Bots made from the [Geppetto template](../crates/core/README.md#bot-templates) have these. An owner can change each of them in the same way. No plugin can be named `tanuki`.

### Marking a tool that only reads

Set `read_only` on a tool that changes nothing, in Tanuki or outside. The [tasks](../crates/core/README.md#delegated-work) that a bot gives itself can use only these tools unless its owner lets them change things. `"external_write": false` says less: such a tool may still change the plugin's own rows.

### Confirming a tool

Set `confirm` on a tool that hands out power, such as one that shares access or connects a service. Each call then waits until a person confirms that tool with those exact arguments, once and within an hour. Anyone who took part in the turn may confirm it, and so may an owner of the bot. An owner who allows the tool doesn't remove this step. An owner who chooses **Ask for approval** takes the decision for themselves, and then only an owner can approve. The notice in the conversation says who can decide and links to the bot's page when `TANUKI_PUBLIC_URL` is set. `GET /bots/{name}/approvals` lists for each person only what they may decide.

### Running tools that aren't known in advance

A service may offer one general tool that runs any of thousands of others. Allowing that tool must not allow everything behind it, so set `resolves` on it and answer `/resolve` with the `permission` and `arguments` of the real call.

Core first checks the general tool, then the permission you name, which has to belong to the same plugin. The stricter answer wins. The approval, the limits and the `bot.tool.called` event use the resolved permission and arguments, and the tool receives exactly those. Core resolves the call again after an approval and stops when the result changed. Put everything the call depends on in the resolved arguments, such as the account. Find it out from the service, never from what the model says about the tool.

- **`open_permissions`** describes permissions that aren't in `tools`, so an owner can set a rule for them. Their names start with the plugin's name and a dot, as in `example.notes.CREATE_NOTE`.
- **`group`** names a broader permission that decides while the tool has no rule of its own, such as `example.notes.write`. `at_most` is the most lenient decision the group may give. Use `approval` for a tool whose effect you don't know. The limits of a group hold for all its tools, also for those with their own rule.

`DELETE /bots/{name}/permissions/{tool}` removes a rule, so the tool follows its group again. An owner who approves a call can allow the tool from then on by sending `"always": true` with the approval. The [Composio plugin](integrations/composio) uses all of this.

Core checks the registered plugin and tool, bot grant, current connection version, participant role, argument limits and any resource scope before dispatch. A managed turn can wait for approval. Core repeats the checks and compares the final arguments with the approved request before execution. [Direct MCP clients](../crates/core/README.md#direct-mcp-clients) need an additional explicit client grant. Direct clients and automatic workflow deliveries cannot use tools that someone has to approve or confirm.

Owners can require exact string values or a prefix on any top-level text argument under **Limits**. All limits must match. The API exposes the catalog at `GET /bots/{name}/permissions`, and `PATCH` there takes `{"decisions": {"<tool>": "allow"}}` to decide many tools at once without touching their limits. For example, send this body to `PUT /bots/{name}/permissions/example_list_issues` to allow the tool for one repository.

```json
{"decision":"allow","constraints":[{"argument":"repo","values":["frontend"]}]}
```

Omitting `constraints` preserves existing limits. An empty list clears the owner's limits. Deployment and connection restrictions still apply.

## Bundling and running it

To bundle one with Tanuki, put it in `plugins/<category>/<name>` and name its crate and program `tanuki-<name>`. The images and releases include every folder there with a `plugin.json`, its `skills` and its `migrations`.

To run one from a checkout, start the host next to Core with the same token and folders:

```sh
export TANUKI_FOLDER=~/tanuki TANUKI_BUNDLED_PLUGINS=$PWD/plugins/integrations
export TANUKI_PLUGIN_HOST_TOKEN=$(openssl rand -hex 32) TANUKI_PLUGIN_HOST_URL=http://127.0.0.1:7438
cargo build --workspace --all-features --bin tanuki --bin tanuki-plugins --bin tanuki-linear
PATH=$PWD/target/debug:$PATH tanuki-plugins &
TANUKI_MORE_PLUGINS=dice target/debug/tanuki
```

## From a crate to a program

Earlier releases could compile a plugin's crate into Tanuki. That is gone, and Tanuki doesn't start while a folder in `plugins/` has no `plugin.json`. The installer refuses the upgrade before it changes anything. To move a plugin:

1. Write its `plugin.json` and let the program answer [the requests](#the-requests). In Rust, [`tanuki-plugin`](../crates/plugin/src) replaces the `tanuki` crate.
2. Keep the names of its tools, events and hooks, because they are stored.
3. Keep `migrations/` as it is. The first `tanuki migrate` moves the tables into the plugin's own schema, with their history. An older release can't find them afterwards, so back up first.
4. Build its pages into [`pages/`](#dashboard-pages).
5. Remove the images you built from your settings: `TANUKI_IMAGE` in `tanuki.env`, or `image` in the chart's values.

A [model provider](#adding-a-model-provider) becomes a worker of its own instead.

## Adding a model provider

A model provider connects the worker's agent loop to a service that hosts models. It is a crate of its own, in this repository or any other, and depends only on `tanuki-provider`. It never runs in Core. The worker sends Core whatever `models` returns, and admins create the models that bots use from that list.

```rust
use std::env::{VarError, var};

use reqwest::{Client, StatusCode};
use serde::Deserialize;
use serde_json::{Value, json};
use tanuki_provider::{
    AssistantContent, Chat, ChatModel, ChatReply, ChatRequest, Message, ModelChoice, ModelError,
    ModelRequest, Provider, SetupError, Usage, UserContent, async_trait,
};

const ADDRESS: &str = "https://models.example/v1/chat/completions";

tanuki_provider::provider!("example", Example::from_environment);

#[derive(Clone)]
pub struct Example {
    client: Client,
    key: String,
}

impl Example {
    async fn from_environment() -> Result<Self, VarError> {
        Ok(Self { client: Client::new(), key: var("EXAMPLE_API_KEY")? })
    }
}

#[async_trait]
impl Provider for Example {
    async fn models(&self) -> Result<Vec<ModelChoice>, SetupError> {
        Ok(vec!["example-large".to_owned().into()])
    }

    fn select(&self, wanted: ModelRequest<'_>) -> Result<ChatModel, ModelError> {
        let chat = ExampleChat { service: self.clone(), model: wanted.model.to_owned() };
        Ok(ChatModel::new(wanted.model, chat).with_context_window(128_000))
    }
}

struct ExampleChat {
    service: Example,
    model: String,
}

#[derive(Deserialize)]
struct Answer {
    choices: Vec<Choice>,
    usage: Tokens,
}

#[derive(Deserialize)]
struct Choice {
    message: Said,
}

#[derive(Deserialize)]
struct Said {
    content: Option<String>,
    #[serde(default)]
    tool_calls: Vec<Called>,
}

#[derive(Deserialize)]
struct Called {
    id: String,
    function: Function,
}

#[derive(Deserialize)]
struct Function {
    name: String,
    arguments: Value,
}

#[derive(Deserialize)]
struct Tokens {
    prompt_tokens: u64,
    completion_tokens: u64,
}

#[async_trait]
impl Chat for ExampleChat {
    async fn ask(&self, request: ChatRequest) -> Result<ChatReply, ModelError> {
        let unavailable = |error: reqwest::Error| ModelError::Unavailable(error.to_string());
        let Example { client, key } = &self.service;

        let sent = client.post(ADDRESS).bearer_auth(key).json(&body(&self.model, &request)).send();
        let response = sent.await.map_err(unavailable)?;
        match response.status() {
            StatusCode::REQUEST_TIMEOUT | StatusCode::TOO_MANY_REQUESTS => {
                return Err(ModelError::Unavailable("it is busy".to_owned()));
            }
            StatusCode::PAYLOAD_TOO_LARGE => return Err(ModelError::Overflow("it is too long".to_owned())),
            status if status.is_client_error() => return Err(ModelError::Rejected(status.to_string())),
            _ => {}
        }

        let answer = response.error_for_status().map_err(unavailable)?.json().await;
        let Answer { mut choices, usage } = answer.map_err(unavailable)?;
        let said = choices.pop().ok_or_else(|| ModelError::Answer("it has no choices".to_owned()))?.message;

        let calls = said.tool_calls.into_iter().map(|Called { id, function }| {
            AssistantContent::tool_call(id, function.name, function.arguments)
        });
        let usage = Usage {
            input_tokens: Some(usage.prompt_tokens),
            output_tokens: Some(usage.completion_tokens),
            ..Usage::default()
        };
        let content = said.content.map(AssistantContent::text).into_iter().chain(calls).collect();
        Ok(ChatReply { content, usage, ..ChatReply::default() })
    }
}

fn body(model: &str, request: &ChatRequest) -> Value {
    let mut messages = vec![json!({"role": "system", "content": request.instructions})];
    messages.extend(request.messages.iter().flat_map(|message| sent(message)));
    let mut body = json!({"model": model, "messages": messages});

    if !request.tools.is_empty() {
        let tools = request.tools.iter().map(|tool| {
            let function =
                json!({"name": tool.name, "description": tool.description, "parameters": tool.parameters});
            json!({"type": "function", "function": function})
        });
        body["tools"] = tools.collect();
    }
    if let Some(tokens) = request.max_output_tokens {
        body["max_tokens"] = tokens.into();
    }
    body
}

fn sent(message: &Message) -> Vec<Value> {
    let reply = match message {
        Message::User { content } => return content.iter().map(asked).collect(),
        Message::Assistant(reply) => reply,
    };

    let text: String = reply.content.iter().filter_map(AssistantContent::as_text).collect();
    let mut said = json!({"role": "assistant", "content": text});
    let calls = reply.tool_calls().map(|call| {
        let function = json!({"name": call.name, "arguments": json!(call.arguments).to_string()});
        json!({"id": call.id, "type": "function", "function": function})
    });
    let calls: Vec<_> = calls.collect();
    if !calls.is_empty() {
        said["tool_calls"] = calls.into();
    }
    vec![said]
}

fn asked(content: &UserContent) -> Value {
    match content {
        UserContent::Text { text } => json!({"role": "user", "content": text}),
        UserContent::Image(_) => json!({"role": "user", "content": "[an image]"}),
        UserContent::ToolResult(result) => {
            let content = json!(result.content).to_string();
            json!({"role": "tool", "tool_call_id": result.call, "content": content})
        }
    }
}
```

This is a whole provider for a service with OpenAI's chat API. It depends on `tanuki-provider`, `reqwest`, `serde` and `serde_json`. The bundled [OpenAI-compatible provider](models/openai_compatible/README.md) already covers most of these services, so write one only for what it can't do.

`select` returns a `ChatModel` around your `Chat`. `ask` gets the whole conversation, the tools and the instructions, and returns a whole reply. The types are plain data:

- A `Message` is a `User` with text, images and tool results, or an `Assistant` with text, reasoning, tool calls and `Opaque` blocks.
- Anything the service needs back unchanged, such as the signature of its reasoning, goes into the `vendor` field of a block or a reply. It can be any JSON. The worker stores it with the conversation and never reads it. A conversation can move to another model, so ignore `vendor` data you don't know.
- Leave out what your service has no use for. `redacted` marks reasoning whose text was withheld.
- `ToolCall::new` accepts arguments as an object or as the text a model wrote. Text that isn't a JSON object is kept, and the worker tells the model.
- Leave token counts at `None` when the service doesn't say. Set `stop` to `Stop::OutOfTokens` when the reply was cut off.
- `input_tokens` includes the tokens read from and written to a cache.

Set what Tanuki can't know on the `ChatModel`:

| Call | To set |
| --- | --- |
| `with_context_window` | The context window, 200,000 tokens when nobody knows it |
| `with_output_limit` | The most tokens a reply can have, so summaries fit |
| `with_price` | Dollars per million tokens. Without a price, a bot can't be limited in dollars |
| `with_price_catalogue`, `priced_like` | A provider in the [genai-prices](https://github.com/pydantic/genai-prices) catalogue, and a similar model to price a new one by |

The worker calls `models` once, when it starts, and stops if that fails. Return at most `OFFERED_MODELS`, each with an ID and a name of up to 200 characters, and only models that can call tools. The summary is what admins choose by, so keep it short. `ModelChoice::with_thinking` lists the thinking levels a model accepts and its default. A model without levels offers no choice, and `wanted.thinking` is then empty.

Return `true` from `takes_unlisted` when `select` accepts IDs that `models` didn't list, so admins can type one. When the list is empty and `takes_unlisted` is `false`, the operator has to name the models in `TANUKI_WORKER_MODELS`.

The error decides what happens to the turn:

| Return | For | What happens |
| --- | --- | --- |
| `ModelError::Unavailable` | A rate limit, an outage or a dropped connection | The turn is tried again after 10 seconds, a minute and five minutes |
| `ModelError::Overflow` | A conversation that is too long | The worker summarizes the conversation and asks once more |
| `ModelError::Rejected` | Any other refusal of the request | The turn ends |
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

Link the crate into a worker of your own, as [`parrot`](../examples/parrot) does. Outside this repository, put the source of the release you run next to your crate, in `tanuki/`. Cargo can't fetch it as a Git dependency, because the repository uses SHA-256 hashes:

```toml
[workspace]
exclude = ["tanuki"]

[dependencies]
tanuki-provider = { path = "tanuki/crates/provider" }
tanuki-worker = { path = "tanuki/crates/worker" }
```

The image is the released one with your program in the place of `tanuki-worker`:

```dockerfile
FROM rust:1.99.1-slim-trixie AS build
RUN apt-get update && apt-get install --yes cmake curl g++ make pkg-config
WORKDIR /source
RUN mkdir tanuki && curl -fsSL https://github.com/ruicaridade/tanuki/archive/refs/tags/v<version>.tar.gz | tar -xz --strip-components 1 -C tanuki
COPY Cargo.toml Cargo.lock ./
COPY src src
RUN cargo build --release --locked

FROM ghcr.io/ruicaridade/tanuki-worker:<version>
COPY --from=build /source/target/release/parrot /usr/local/bin/tanuki-worker
```

Give it to one worker, so the others keep the released image. In the [chart](../deploy/helm/tanuki/README.md#build-your-own-images) that is the worker's `image`. With Docker, name the worker in `compose.yaml` of [your folder](../deploy/compose/README.md#your-folder), next to `workers/parrot.env`:

```yaml
services:
  worker-parrot:
    image: registry.example.com/me/parrot:<version>
```

Build it again before each upgrade. Start the worker with `TANUKI_WORKER_PROVIDER=example`. Core needs no change and no rebuild: register a runtime named `example` in [`TANUKI_RUNTIMES`](../crates/features/remote/README.md).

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
