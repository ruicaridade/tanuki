# Tanuki Core

Core runs the API, event processing and workflow engine in one process. Its [plugins](../../plugins/README.md) run as programs beside it. A [worker](../worker/README.md) claims each model turn. You can also [connect an MCP client](#direct-mcp-clients) directly to Core.

## Run

The [server](../server) crate builds `tanuki`, with Tanuki's own [features](../features). Set `TANUKI_PLUGINS` to the ones you want, as in `TANUKI_PLUGINS=memory,slack`. [A folder of your own](../../examples/folder/README.md) adds skills, MCP servers and plugins to it.

`tanuki check` reads the settings and the folder, says what is wrong and changes nothing.

`tanuki migrate` brings the database up to date instead of starting the server. The [plugin guide](../../plugins/README.md) shows how to write a plugin. Register [third-party MCP integrations](../../plugins/README.md#third-party-mcp-integrations) through `TANUKI_MCP_SERVERS` and grant each bot the tools it needs.

Each [release](https://github.com/ruicaridade/tanuki/releases) has the `tanuki`, `tanuki-worker`, `tanuki-computer`, `tanuki-plugins` and [`tanuki-acp`](../features/agent_access/acp/README.md) binaries for Linux on x64 and ARM64. Check a download against its checksum and the record of the workflow that built it:

```sh
sha256sum --check --ignore-missing SHA256SUMS
gh attestation verify "tanuki-<version>-linux-$(uname --machine).tar.gz" --repo ruicaridade/tanuki
```

Run one Core replica. Stop it before applying migrations. Deploy workers separately and keep model credentials on the workers. Deploy with [Docker Compose](../../deploy/compose) on one server, or with the [Helm chart](../../deploy/helm/tanuki) in a cluster. Each release publishes both together with their images. Without an [adapter](../adapter/README.md) for their [computers](../features/computers/README.md) bots still answer, but have no shell and no files.

## Settings

Admins change limits, plugins and MCP servers [in the dashboard](#settings-in-the-dashboard). Core reads the rest from these environment variables, and from a `.env` file in the working directory.

| Variable | Value |
| --- | --- |
| `TANUKI_DATABASE_URL` | The PostgreSQL URL. Required. |
| `TANUKI_SECRET_KEY` | A persistent random key of at least 32 characters that seals connection credentials. Losing it makes them unreadable. |
| `TANUKI_PUBLIC_URL` | The address people and services use to reach Core. |
| `TANUKI_ADMIN_EMAILS` | The admins' email addresses, separated by commas. |
| `TANUKI_PLUGINS` | The plugins to enable, separated by commas. Admins can add others, but not turn these off. |
| `TANUKI_MORE_PLUGINS` | More of them, for a deployment that already sets a default list. |
| `TANUKI_PLUGIN_HOST_URL`, `TANUKI_PLUGIN_HOST_TOKEN` | Where the host of [plugins that run as programs](../../plugins/README.md) listens, and the token of at least 32 characters it shares with Core. |
| `TANUKI_PLUGIN_API_ADDRESS`, `TANUKI_PLUGIN_API_URL` | Where Core answers those plugins, `127.0.0.1:7439` by default, and the address they use for it when they run on another machine or container. Never publish it. |
| `TANUKI_BUNDLED_PLUGINS` | The folder with the `plugin.json` of each bundled one. The images set it. |
| `TANUKI_FOLDER` | A folder with [`skills` and `mcp.json`](../../examples/folder/README.md#skills-and-mcp-servers) of your own. Core reads it when it starts, and doesn't start when something in it is wrong. |
| `TANUKI_HOST`, `TANUKI_PORT` | Where Core listens, `127.0.0.1` and `7434` by default. |
| `TANUKI_HEALTH_PORT` | A second port that serves only the health probes, so a full connection limit can't make a healthy Core look dead. Unset by default. |
| `TANUKI_TURN_TIMEOUT` | The longest a turn may run, in seconds. 900 by default. |
| `TANUKI_TURN_REQUEST_LIMIT` | The most model requests in one turn. 50 by default. |
| `TANUKI_HOP_LIMIT` | How many times bots may trigger one another in a row. 4 by default. |
| `TANUKI_BOTS_PER_PERSON` | How many bots made by someone who isn't an admin may exist at once, whoever owns them now. 20 by default. Setting this or one of the next three locks it in the dashboard. |
| `TANUKI_DEFAULT_HOURLY_REQUESTS` | The model requests an hour for a bot whose owner set no such limit. 1000 by default. |
| `TANUKI_DEFAULT_DAILY_USD` | The dollars a day for a bot whose owner set no such limit. 50 by default. |
| `TANUKI_DAILY_USD` | The dollars a day all bots may spend together. Unset by default. |
| `TANUKI_EXECUTION_CONCURRENCY` | How many hooks run at once in each queue. 10 by default. A hook that waits, as for an approval, takes no place, and neither does a turn that a worker runs: your workers limit those. A person can have 100 requests waiting. Tanuki declines more and tells them. |
| `TANUKI_REQUESTS_PER_MINUTE`, `TANUKI_REQUESTS_PER_HOUR` | The HTTP requests one signed-in person may send, 600 and 12000 by default. |
| `TANUKI_CLIENT_ADDRESS_HEADER` | The header in which your proxy writes the client's address. See [client addresses](#client-addresses). |
| `TANUKI_ADDRESS_REQUESTS_PER_MINUTE` | The requests one client address may send in a minute. 1200 by default. |
| `TANUKI_CONNECTION_LIMIT` | How many connections may be open at once. 2048 by default. |
| `TANUKI_RUNTIMES` | A JSON array of the [runtimes and worker pools](../features/remote/README.md) that run bots. |
| `TANUKI_MCP_SERVERS` | A JSON array of [third-party MCP servers](../../plugins/README.md#third-party-mcp-integrations). |
| `TANUKI_MCP_GRANTS` | A JSON array of [direct client grants](#direct-mcp-clients). |

Each plugin's README lists its own.

### Settings in the dashboard

Admins find these under **Settings → General**. Anything also set by an environment variable, `mcp.json` or `Tanuki::plugin` shows a lock and keeps that value.

| Setting | Takes effect |
| --- | --- |
| Limits on spending, model requests and bots | At once |
| Integrations and your own plugins. The `built_in` ones, such as `memory`, are chosen only in `TANUKI_PLUGINS` | After a restart |
| [MCP servers](../../plugins/README.md#third-party-mcp-integrations) and the tools bots may use | After a restart |

**Restart** waits for running turns and starts Core again in the same process, so nothing needs a deploy. A plugin that lacks its environment variables can't be turned on. If the added plugins and servers keep Core from starting, it starts without them and shows why on that page.

`tanuki migrate` creates the tables of every feature and plugin that can run, so turning one on needs no migration.

| Route | Purpose |
| --- | --- |
| `GET /settings` | Returns the settings, what is locked and whether a restart is needed. |
| `PATCH /settings/limits` | Changes the limits you send. `null` removes `daily_usd`. |
| `PUT /settings/plugins/{name}` | Takes `enabled`. |
| `POST /settings/mcp-servers` | Adds a server from `name`, `url` and `tools`. |
| `PUT`, `DELETE /settings/mcp-servers/{name}` | Changes or removes it. |
| `POST /settings/mcp-servers/tools` | Lists the tools of a server from `name`, `url` and an optional `token`, which isn't stored. |
| `POST /settings/restart` | Restarts Core once the running turns finish. |

### Plugins with data of their own

A plugin that runs as a program and stores data gets its own schema and login in the same database. `tanuki migrate` creates both, so Core's login needs `CREATEROLE`:

```sql
ALTER ROLE tanuki CREATEROLE;
```

The bundled PostgreSQL needs nothing. `migrate` also takes away everyone's right to create tables in the schema `public`, which old servers grant.

The passwords come from `TANUKI_SECRET_KEY`. Run `tanuki migrate` after you change the key or restore a backup. Restore with `pg_restore --no-owner`, because a backup doesn't hold the logins.

The first `migrate` moves the tables of a plugin that used to be linked into Core. Stop Core first. An older release can't find them afterwards, so going back takes the backup from before.

### Client addresses

Core limits requests by client address only when `TANUKI_CLIENT_ADDRESS_HEADER` names a header, such as `X-Forwarded-For` or `CF-Connecting-IP`. Name one that your proxy always sets or appends to, and let nobody reach Core around the proxy. Otherwise a client can write any address it likes. When the header holds a list, Core uses the last entry, which is the one the nearest proxy wrote.

Everyone behind one address shares its limit, so raise it for a large office. Core only limits what the header says and can't tell who wrote it: a worker that can reach Core directly could write another address and use up its limit. IPv6 addresses count by their /64 network. The health probes are never limited. Every limit answers 429 with `Retry-After`.

Core closes a connection that takes over 100 seconds to send a request's headers, or that stays idle that long between requests. A request body must arrive within 30 seconds, and Core holds no database connection while it waits.

### Models

Admins create the models that bots use on the dashboard's **Models** page. A model has a name, a provider, one of the models that provider offers, and the thinking levels bots may choose. A provider that takes other model IDs also lets you type one. One model is the default. Built-in bots use it, and so does every bot that names no model, so changing the default changes them all.

The first time a provider offers up to 20 models, Core creates them for you. From a longer list, you pick.

| Route | What it does |
| --- | --- |
| `GET /models`, `POST /models` | Lists the models, or creates one |
| `PUT /models/{id}`, `DELETE /models/{id}` | Changes or deletes one. A model in use can't be deleted |
| `GET /models/providers` | Lists what each provider offers |
| `PUT /models/default` | Chooses the default |

### Bot templates

A new bot starts blank or from a template, which holds a profile, a soul, skills and the tool permissions it suggests. Creating a bot copies the template, so changing one later never changes a bot. Tanuki brings templates for [common engineering roles](templates), and [`templates/` in your own folder](../../examples/folder/README.md#bot-templates) adds more. One with the name of a bundled template replaces it.

A template is a folder with a `BOT.md` and, optionally, `skills/<name>/SKILL.md`. The top of `BOT.md` is the profile and the rest is the soul:

| Field | Holds |
| --- | --- |
| `display_name`, `description`, `avatar` | What people see |
| `thinking` | A thinking level, used on the dashboard when the default model offers it |
| `builtin_tools`, `tools` | The bot's tools, by the names in the API |
| `permissions` | Tools with `allow`, `approval` or `deny` |

A new bot gets the permissions right away. Those of an integration wait on its Permissions tab as suggestions until the bot is connected and an owner allows them. A template's skill is left out when every bot already has one of that name.

| Route | What it does |
| --- | --- |
| `GET /bot-templates`, `GET /bot-templates/{name}` | Lists the templates, or returns one |
| `POST /bot-templates/{name}/bots` | Creates a bot with that template's skills and permissions. The body is the same as for `POST /bots` |

The `geppetto` template is a bot that makes other bots, and can use the templates too. `PUT /bots/{name}/openness`, or the switch on a bot's Access tab, lets everyone who can sign in use a bot.

### Spending

An owner's own limits always win over the [defaults](#settings-in-the-dashboard). A model without a known price counts towards the request limit, and stops the bot only when its owner set a limit in dollars. Workers that don't report each model request aren't covered by the defaults.

### Delegated work

A bot can split a large job with its `delegate_tasks` tool, which gives tasks to itself or to the members of [a team it leads](#teams). Without a team, each task is a turn of the same bot in a fresh session, so it waits for a worker, survives a restart and counts towards the bot's limits like any other turn. The bot's own turn ends once the tasks have started. When all tasks of one call have ended, Core starts another turn in the same conversation with the results, and that turn's reply answers the person. A bot can make several calls, and each reports on its own. `list_tasks` shows it what is still running.

An owner of the bot that hands out the work sets its limits under **Delegated work** on the bot's Permissions tab, or through `PUT /bots/{name}/controls/tasks`:

| Field | Default | Meaning |
| --- | --- | --- |
| `per_request` | 20 | The tasks a bot can start for one request, up to 200. A check counts as a task, and so does a [question between teammates](#questions-between-teammates). |
| `at_once` | 5 | The tasks of this bot that run at the same time, up to 50. Each one needs a free worker, so start more workers before raising it. A task that waits for a teammate's answer doesn't count. |
| `budget_usd` | 5 | The dollars that the tasks of one request can cost. Once they are spent, running tasks finish and no more start. A model without a known price counts as nothing, and so does a task that failed without reporting its usage. |
| `allow_changes` | `false` | Whether the tasks a bot gives itself can use tools that change something. |
| `require_checks` | `false` | Whether every task needs a check. Otherwise the bot can skip one when it gives a reason. |

Unless changes are allowed, a task that the bot gives itself gets only the allowed plugin tools marked `read_only`. It never gets Core's own tools, so it can't start tasks, and it can't use the `subagent` tool. Its shell and file tools work on the bot's one computer, which its tasks share, so tell each to use its own folder when they change files. A bot can go through 10 rounds of tasks and results for one request, and the limits count all of them together. It can do so only in a conversation it answers, so workflow steps and schedules can't. Deny `delegate_tasks` in the bot's permissions to turn this off, or set it to ask for approval.

Stopping a message stops its tasks too. In a chat app, ask the bot to stop them.

### Check tasks

Every task says in `check` how its result is checked. `{"expect": "CI passes and a test covers the bug", "by": "reviewer"}` has another bot compare the result with what was expected. Without `by`, the bot does it itself in another fresh session. `{"skip": "A quick lookup"}` skips the check, and the reason is kept with the task. A call that leaves out `check` is refused.

A check starts once its task has completed. It gets the task, what was expected and the result, and answers PASS, FAIL or UNSURE with evidence. The bot that asked receives the result and the check together and decides what to do, so Core never retries a task by itself. A bot can't check work it was handed by name. A bot that checks its own task can only look things up, even with `allow_changes`. Another bot keeps its own permissions and is told not to change anything.

Checks count towards all the limits above. When the budget runs out or a check fails to finish, the result is reported as not checked. A task that didn't complete isn't checked.

### Teams

A team lets one bot, its leader, hand work to others. The leader's instructions list only the name and purpose of each team it leads. It picks one, calls `open_team` to see what each member is and does there, and names the team in `delegate_tasks`. Each task's `bot`, and the bot that checks it, must then be a member. The leader is an ordinary bot, so what makes it good at this is its soul and its model.

A team has a name, a purpose, a leader and up to 50 members, each with a role that says what it does on this team. The leader is a member too, and can lead up to 20 teams. Manage teams on the dashboard's Teams page, by asking a bot made from the [Geppetto template](#bot-templates), which has a person confirm each change, or through the API:

| Route | Does |
| --- | --- |
| `GET /teams` | Lists the teams whose leader you can use, or that a bot you can edit is on. `hidden_members` counts the members you have no access to. |
| `POST /teams` | Creates a team from `name`, `purpose`, `leader` and `members`, a list such as `[{"bot": "backend", "role": "Changes the API"}]`. |
| `PATCH /teams/{name}` | Changes what you send. `members` adds bots or changes their roles, and `remove` lists the bots to take off the team. |
| `DELETE /teams/{name}` | Deletes the team and keeps its bots. |
| `GET /team-threads` | Lists the 100 [threads](#team-threads) with the latest activity that you take part in, across teams. |
| `GET /teams/{name}/threads` | Lists the [threads](#team-threads) you can see, newest first. Send the last `id` as `before` for older ones. |
| `GET /teams/{name}/threads/{thread_id}` | Returns the latest 50 entries of a thread, newest first, and the bots you can write to. `before` works here too. |
| `POST /teams/{name}/threads/{thread_id}/messages` | Sends `text` to the bots it mentions, or to the leader. |

Managing a team takes edit access to its leader, because the purpose and roles end up in what the leader reads, and use access to each bot that you add. Someone who can edit a member can always take it off the team. To keep a bot off teams altogether, turn off **Can join and lead teams** in its profile, or send `can_join_teams`. It has to leave its teams first. A bot that leads a team can't be deleted until the team has another leader or is gone.

The leader starts the work, so its limits for [delegated work](#delegated-work) apply. Changing a team never raises them.

A task for a teammate differs from one that the bot gives itself:

- **Its own bot.** The teammate works with its own soul, model, memory, skills, connections and permissions, and its own spending limits apply as well as the leader's.
- **A conversation that lasts.** Each pair of conversation and teammate has one session, whose key starts with the key of the conversation that asked. A later task from there continues it. The teammate sees the tasks it was given, not the conversation they came from.
- **Questions and results go to the leader.** A teammate that needs a decision ends its reply with a question. The leader answers it in a new task, or asks the person.
- **Approvals go to the person.** They show the teammate's name in the chat or editor where the work was asked for, or as a notice in a chat app. The rules on who may approve are the teammate's own.

Being on a team never gives anyone more access. Everyone who took part in the request needs access to the teammate, or the leader doesn't see it. Core checks this when the task is handed over, when it starts and again at every tool call, so someone with `use` access can't have the teammate change its own skills or profile, and work stops being possible once access is taken away. A teammate can't hand work on to others, but it can ask them something.

### Questions between teammates

While a bot works on a task for a team, `ask_teammate` lets it ask another member one question. It then ends its turn. Its task stays open with the status `waiting`, and the answer starts its next turn in the same conversation. The leader hears nothing until the task has really finished, and only then does a check run.

- **One question, one turn.** The teammate's final reply is the answer. It answers in the conversation it already has with this team's leader, after any turn that is running there. A question has no check, even when the leader's owner wants every task checked. When the teammate fails or the budget runs out, the bot that asked is told so and goes on.
- **The leader's limits.** The leader started the work, so a question counts towards its tasks per request, its budget and the tasks that run at once.
- **No circles.** A bot can't ask one that is already waiting for it, directly or through others. That always includes the leader. It ends its turn with the question as its reply instead.
- **The same access.** Everyone who took part in the request needs access to the teammate, and only current members of the team can ask and be asked.

Stopping a message stops the questions behind it too. Deny `ask_teammate` in a bot's permissions to keep it from asking. The tool is listed there once the bot is on a team.

### Team threads

A team has one thread for each conversation that its leader handed work out from. The thread shows the tasks, checks and questions with their results, what people wrote and what the bots replied. It reads like a group chat: a task is a message from the leader, and the result is a separate message from whoever did it. Open it from the team's page on the dashboard. Tanuki puts it together from what it already stores each time someone reads it, so tasks leave it when they are [deleted](#retention).

A person can write in the thread. A message goes to the members it mentions by handle, such as `@backend`, or to the leader when it mentions nobody. Core refuses one that mentions only bots that can't answer there.

- **Who sees it.** A thread is never more visible than its conversation. You see the threads of your own private chats and API sessions, and those of [shared chats](../features/chat/README.md) and public channels when you can use the leader. Nobody sees the thread of a private channel or a direct message in a chat app here, because Core can't tell who is in it. Work by a bot that you can't use is left out.
- **Writing means taking part.** Everyone who wrote in the thread counts as a participant from then on. The bots then do only what all of them have access to, including in later requests from the same conversation. A turn that is already running keeps the access it started with unless it reads the message.
- **A message to a teammate** reaches it in the conversation it has with this leader. If it is working there, it reads the message before its next model request and its task's result is the answer. Otherwise it answers in the thread. The leader isn't told. A message isn't a task, so the leader's task limits don't count it, but the teammate's own spending limits do.
- **A message to the leader** continues the original conversation. It can hand out more work, and its reply is posted where that conversation takes place. In a chat app this continues the last request that handed work to the team, so the limits per request keep counting.

Stopping a message stops the teammates that are answering in its thread too. Bots have no tool for posting in a thread. They reach each other only through `delegate_tasks` and `ask_teammate`.

### Statuses

A bot writes one line about its work with `set_status`, and people see the latest one next to its name on the dashboard's Home page. `GET /statuses` lists them for the bots you can use, newest first. A line written in a private conversation is `private` and only that person sees it. One from a conversation that turns private later is deleted. Deny `set_status` in the bot's permissions to turn this off.

### System status

Admins see each part of Tanuki on the dashboard's **System** page: the database, the plugin host, every plugin, the workers, the computers and the sign-in. Each is working, not working or not set up, with the next step. `GET /system` returns the same list. Core checks the parts when someone asks, all at once, gives each 3 seconds and keeps the answer for 10. A stopped plugin stays stopped. One that [listens](../../plugins/README.md#listening) works only while it is connected. Running MCP servers aren't checked, so one is listed only when Tanuki started without it. While the database is down nobody can sign in, so use the health probes then.

### Retention

Every hour Core deletes the execution records of hooks that finished more than 7 days ago. Files of a message that was never posted go after 7 days too. It also drops tasks that ended more than 90 days ago, hook failures that nobody retried or resolved for 90 days, and the deduplication keys of events that were [archived](../features/archive/README.md) and are older than 90 days. The events themselves stay until they are archived.

## Move from the Python release

The Rust release uses the same database, events and worker protocol. Bots, conversations, connections and schedules carry over.

1. Upgrade to the last Python release and run its migrations. `tanuki migrate` refuses an older database.
2. Back up the database. The Python release can't read conversations that a Rust worker has saved, so going back means restoring the backup.
3. Stop Core and every worker.
4. Keep `TANUKI_SECRET_KEY` and `TANUKI_PLUGINS`, and describe your worker pools in `TANUKI_RUNTIMES`.
5. Run `tanuki migrate`. It takes over the tables and puts work that was waiting or running, such as an open approval, back in the queue.
6. Start Core and the Rust workers. Don't let Python and Rust workers share a pool.

A plugin written in Python has to be ported. The [plugin guide](../../plugins/README.md) shows the Rust API.

This release is also stricter. Check these before you upgrade:

- `TANUKI_SECRET_KEY` needs at least 32 characters. Connections have to be entered again after a new key.
- Your sign-in provider must use HTTPS and send `email_verified`. If it can't send that, see [OIDC](../features/auth/README.md#openid-connect).
- A bot that needs more than 1000 model requests an hour or 50 dollars a day needs its own limits or higher defaults.
- A bot that posts through a subscription needs one that names the channel.
- Creating or sharing a bot, connecting it to a service and changing its settings in chat wait until a person confirms. An unanswered request expires after an hour.
- An admin has to install each update of a skill package.
- In Slack, guests and people from other workspaces can no longer use bots. A bot whose Slack app existed before the upgrade reads nothing there until it has [an app token](../../plugins/integrations/slack/README.md#moving-an-app-to-socket-mode).

## Direct MCP clients

An MCP client can list and call Tanuki tools through `POST /mcp` without running a model in Tanuki. The endpoint uses stateless Streamable HTTP.

To message bots instead, enable [agent access](../features/agent_access/README.md), where people create their own tokens.

### Grant access

Supply a JSON array in `TANUKI_MCP_GRANTS`. Each grant needs four fields.

| Field | Value |
| --- | --- |
| `token` | A unique random bearer token of at least 32 characters |
| `user_id` | An existing Tanuki user's UUID |
| `bot` | The bot's name |
| `tools` | An explicit list of allowed tool names |

Keep tokens in deployment secrets. Send the token in the `Authorization` header as `Bearer <token>`. Use HTTPS outside loopback. Tanuki rejects requests with an `Origin` header.

### Check the grant

Start with a bot made from the [Geppetto template](#bot-templates) and `["list_bots", "list_models"]`. Call `tools/list` to see which tools the user can access. Tanuki checks permissions on every request and runs integrations under the bot's assigned accounts. Plugin tools also require an explicit [bot permission](../../plugins/README.md#tool-permissions). To let a client write in a channel, list `send_message` and the permission of the plugin that owns the channel, such as `send_slack_message`. A paused bot is unavailable, and so is a tool that an owner has to approve. A tool that a person confirms answers that it can only be used in a conversation with the bot.

A deployment without a model provider can serve tools. Its bots need a [model](#models) before they can run a turn.

## Architecture

Tanuki turns messages, schedules and changes in connected services into durable workflows. It is one Cargo workspace.

| Folder | What it holds |
| --- | --- |
| [`crates/tanuki`](../tanuki) | Everything a feature is built from: events, hooks, roles, tools, turns, dependency injection and the shared schemas, models and queries |
| `crates/core` | The application: events, workflows, bots, sessions, steering, permissions, approvals, telemetry and delivery |
| [`crates/plugin`](../plugin) | What a [plugin that runs as a program](../../plugins/README.md) is built from in Rust |
| [`crates/host`](../host) | `tanuki-plugins`, the program that starts those plugins and passes calls on to them |
| [`crates/provider`](../provider) | What a [model provider](../../plugins/README.md#adding-a-model-provider) is built from. A provider runs in the worker, never in Core |
| [`crates/worker`](../worker/README.md) | Claims a turn that fits its models and runs the agent loop. It calls tools through Core over MCP and runs no command for a bot |
| [`crates/computer`](../computer) | The program inside a bot's computer. It runs commands, serves files and keeps the browser. Its file tools come from [Rig](https://github.com/0xPlaygrounds/rig), under [its license](../computer/licenses/file-tools.txt) |
| [`crates/adapter`](../adapter), [`crates/docker`](../docker), [`crates/kubernetes`](../kubernetes) | What an adapter is built from, and one program per place that computers can run |
| [`crates/protocol`](../protocol) | The messages between Core, plugins, workers, computers and adapters |
| [`crates/macros`](../macros) | The attributes that `crates/tanuki` re-exports |
| [`crates/server`](../server) | The default binaries, `tanuki` and `tanuki-worker`, with every feature and one Cargo feature for each model provider |
| [`crates/xtask`](../xtask) | `cargo xtask`, which builds, checks and runs a checkout. `cargo xtask help` lists its commands |
| [`crates/features`](../features) | Tanuki's own features, such as the dashboard, memory and workflows. Each is a crate that Core always links |
| [`plugins`](../../plugins/README.md) | One program per integration, and one crate per model provider |
| [`deploy/compose`](../../deploy/compose/README.md), [`deploy/helm/tanuki`](../../deploy/helm/tanuki/README.md) | Running everything on one machine with Docker, or in a cluster |
| [`examples`](../../examples) | A folder that a user keeps outside this repository, and a worker with a model provider of one's own |

In `crates/core/src`, `engine` runs hooks for events, `turns` holds what a bot turn needs, `policy` decides what a bot may do and `mcp` serves and calls tools. `routers`, `services`, `queries`, `hooks` and `tools` hold one file per feature.

- **Events.** The event log matches each event with its hooks and enqueues one DBOS workflow per match in the same transaction. A failed hook runs again after 10 seconds, a minute and five minutes. DBOS only executes, and the event log stays the record of what happened. Core runs as one replica, and DBOS resumes interrupted workflows when it starts again.
- **Listening.** Core holds one request open to each plugin that [listens](../../plugins/README.md#listening), stores each batch of events in one transaction and confirms it afterwards. A hold of 45 seconds in `plugin_listeners` is renewed every 15 and checked in that transaction, so of two Cores only one listens and the other takes over. An event that can never be stored is refused, and only a passing failure ends the request. Core listens until its last turn has ended, because what arrives during a shutdown can still steer a running turn, and the rest waits in the database for the next Core. So the plugin host has to stop after Core.
- **Turns.** `BotTurnService` prepares a `HarnessTurn` and dispatches it through the selected `Runtime`. A turn commits as it goes, so it resumes from its last checkpoint. The transcript, the completed event and the cleanup of pending hooks commit together.
- **Steering.** A turn requested while another runs in the same conversation steers it when the request has the same subscription settings and no more hops. The running turn takes the message before its next model request. A message that arrives after `end_turn`, or an input that isn't `steerable`, such as a Slack message with files, waits for its own turn, and so does every request after it.
- **Answers.** What a bot writes outside `send_message` is private. A bot that was addressed ends its turn with `end_turn`; Core reminds it once, then posts a notice. Tasks, checks, teammate answers, workflow steps and isolated turns return their final text instead.
- **Computers.** Each bot has one computer, with a disk that all its conversations share, from the plugin with the role `Computers`. The bot wakes it with its first command. A computer with a running turn or a background command never makes room for another.
- **Sessions and memory.** `bot_sessions` holds the context the model sees, which compaction may rewrite. The `memory` plugin keeps the raw transcript, which bots search. Public conversations are searchable everywhere. DMs, private channels and private API sessions see public sessions plus their own. `BotConversation::send_shared_message` writes to a session that is public to everyone who can use the bot.

## Development

To run a release, [install the published chart](../../deploy/helm/tanuki/README.md#install). To try Tanuki from a checkout, install Docker, [k3d](https://k3d.io), `kubectl` and [Helm](https://helm.sh), and run `cargo xtask develop`. It creates a cluster named `tanuki` with a kubeconfig of its own under `data/`, builds both images, installs the chart with a local sign-in and prints how to open it and the password. Run it again after a change. Set `TANUKI_CLUSTER` for a second cluster, and add Helm options after it.

To work on the code, also install Rust, Node.js 24, the PostgreSQL client `psql` and [prek](https://prek.j178.dev).

From the repository root, run `cargo xtask setup`, then `cargo xtask database` and `cargo run --bin tanuki -- migrate` for local PostgreSQL. Run `cargo xtask check` for verification and `cargo xtask build` to build the server and the dashboard. `cargo xtask audit` checks dependencies for known vulnerabilities, licenses and sources, and needs [cargo-deny](https://github.com/EmbarkStudios/cargo-deny). To accept an advisory, add it to `deny.toml` with the reason.

Build the server with `cargo build --workspace --all-features --bin tanuki`. It then shares its compiled dependencies with the tests, while a plain `cargo build` compiles many of them a second time.

The [contributor guide](../../AGENTS.md) holds the rules for changes, and the [repository skills](../../.agents/skills) help with common tasks.
