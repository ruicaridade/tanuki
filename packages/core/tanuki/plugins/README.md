# Bundled plugins

Import a plugin from `tanuki.plugins.<category>.<name>`. Each category is a Python subpackage. Register plugins individually with their existing names. For example, `Tanuki(plugins=["chat", "memory"])` enables two plugins from different categories.

| Subpackage | Plugins |
| --- | --- |
| `harnesses` | [Worker pools](harnesses/remote/README.md) |
| `interfaces` | [Activity](interfaces/activity/README.md), [Chat](interfaces/chat/README.md), [Dashboard](interfaces/dashboard/README.md) |
| `automation` | [Maintenance](automation/maintenance/README.md), [Outcomes](automation/outcomes/README.md), [Schedules](automation/schedules/README.md), [Workflows](automation/workflows/README.md) |
| `capabilities` | [Browser](capabilities/browser/README.md), [Memory](capabilities/memory/README.md), [Skill packages](capabilities/skill_packages/README.md) |
| `integrations` | [Datadog](integrations/datadog/README.md), [GitHub](integrations/github/README.md), [Google Drive](integrations/google_drive/README.md), [Linear](integrations/linear/README.md), [Sentry](integrations/sentry/README.md), [Slack](integrations/slack/README.md) |
| `identity` | [Cloudflare Access](identity/cloudflare_access/README.md), [OpenID Connect](identity/oidc/README.md) |
| `infrastructure` | [Archive](infrastructure/archive/README.md), [Code Interpreter](infrastructure/code_interpreter/README.md) |

## Writing a plugin outside this repository

Import from `tanuki.plugin`. [It](../plugin/__init__.py) exports the roles, base classes, schemas and dependencies that Core supports for other packages. Anything imported from another module can change without notice. These import nothing else from Core, so copy the one closest to your plugin.

| To build | Copy |
| --- | --- |
| Tools and storage | [Memory](capabilities/memory) |
| A connected service | [Datadog](integrations/datadog) |
| A chat service or anything that replies | [Pager](../../../../.agents/skills/tanuki-plugins/scripts/chat_plugin.py) |

```python
from tanuki.plugin import Plugin, PluginTables, PluginTurn, Tool, ToolContext, tool
```

Register an instance with `Tanuki.register`. The [trust rules](#trusted-python-extensions) below apply.

To add dashboard pages, implement `DashboardFrontend` and build them with the [dashboard SDK](interfaces/dashboard/web/sdk/README.md).

To store data, give the plugin its own metadata and migration folder. Every table name starts with the plugin's name.

```python
class ForecastBase(TanukiBase):
    __abstract__ = True
    metadata = MetaData(naming_convention=NAMING_CONVENTION)


class ForecastPlugin(Plugin):
    name = "forecast"
    tables = PluginTables(metadata=ForecastBase.metadata, migrations=Path(__file__).parent / "migrations")
```

Create the migration folder, then point `TANUKI_DATABASE_URL` at a development database and generate a migration with `tanuki-plugin-migration forecast.plugin:ForecastPlugin "Add readings"`. Include the folder in the package you publish. Call `Tanuki.migrate()` instead of running `tanuki-migrate`. It upgrades Core first and then each registered plugin, which keeps its own history in `alembic_version_<plugin>`. The startup probe fails while any of them is out of date.

## Dispatching turns

A [RuntimePlugin](../plugin/runtime.py) registers model choices and dispatches turns. The [model catalog](../lib/turns/model_catalog.py) resolves each bot's `<runtime>:<model>` to a registered runtime. Workers in that runtime claim compatible turns. Override `drain` to finish running turns before Core shuts down. [Runtime](../../../runtime/README.md) owns harness implementations and model clients.

[Core](../services/bot_turn.py) gathers instructions, skills and authorized tools. Workers receive skills with the assignment and access tools over MCP. Isolated turns omit conversation history, steering and tools. They can request structured output.

Core stores the returned state with its runtime name and harness type. Start a new session to switch runtimes.

## Starting resources

Open clients, pools and caches in `lifespan` and yield the object that owns them. Core stores it by its class until shutdown.

```python
class ForecastPlugin(Plugin):
    name = "forecast"

    @asynccontextmanager
    async def lifespan(self, tanuki: PluginContext) -> AsyncGenerator[ForecastApi]:
        async with httpx2.AsyncClient(timeout=30) as client:
            yield ForecastApi(client=client)


ForecastApiDep = Annotated[ForecastApi, Depends(resource(kind=ForecastApi))]
```

Hooks, routers and providers declare `ForecastApiDep`. Plugin methods such as `turn` read `self.tanuki.resources.get(kind=ForecastApi)`, and `self.inject` resolves a provider outside a request. Replace a resource in a test with `app.dependency_overrides[resource(kind=ForecastApi)]`.

## Replying to events

A plugin whose events can carry a reply combines `Observer` with [ReplyChannel](../plugin/replies.py). Set `reply_origin` to the event that starts a conversation and yield a `ReplyProtocol` from `replies`. The role's own hooks decide when to post an answer or a notice, refuse access or mark a hop limit, load the origin event and call the matching method. Return `True` from `refuse_access` when it told the person, so the event log says so. Set `reply_receipt` when posting emits an event that confirms delivery. A subscription to any other event must use `delivery: none`, so an answer can never disappear.

Use the role to send an answer somewhere else. A plugin that shows answers from Tanuki's own events doesn't need it. [Chat](interfaces/chat/plugin.py) reads each answer from the event store and only tracks the status of its threads.

[SlackReplies](integrations/slack/replies.py) is the complete implementation. Set `reply_receipt` only when workflows should wait until a message was posted.

## Writing to an outside service

Declare a hook that posts, comments or creates something outside Tanuki with `external_write=True`. Core then runs it once. If it fails, Core assumes that the write may have happened and never repeats it, so nobody sees the same comment twice.

Tell Core when you know better. Raise an error that subclasses `UnwrittenError` when the service certainly did nothing, and Core tries again with growing delays. Add `PermanentError` when trying again can't help. `WriteFailures` picks between your three error classes for an HTTP client:

```python
FAILURES = WriteFailures(
    uncertain=ForecastError, unavailable=ForecastUnavailableError, refused=ForecastRefusedError
)

try:
    response = await client.post(url, json=body)
except httpx2.HTTPError as error:
    raise FAILURES.unanswered(error=error)("couldn't reach the service") from error

if response.is_error:
    raise FAILURES.answered(response=response)(f"HTTP {response.status_code}")
```

It treats a failed connection and a rate limit as unavailable, an invalid request as refused, and a timeout or a server error as uncertain. Make only one write per hook, or an error in the second would repeat the first.

## Telling people about failures

Core writes every failure message and hands it to `ReplyProtocol.post_notice`, which posts the text as it is. A plugin never writes its own apology. These cases produce a notice:

- a turn, a reply or a hook behind the request finally failed
- the bot is paused or reached a limit
- a tool waits for approval
- an automation created in the conversation failed or needs attention

`post_notice` may run twice, and it also runs while the bot is paused. When it raises, Core tries again after 10 minutes, one hour, six hours and a day, then emits `bot.notice.failed`.

Every hook that gives up leads to a notice. Set `silent_failure=True` on a hook when nobody would miss its work, such as a typing indicator, or when another event already reports the failure. To tell someone about something that isn't a failure, declare `NoticeDep` and call `tell_requester` with the event it concerns, or `tell_home` with that event and the automation's subscription ID.

## Following a request

Everything `context.events.emit` records carries the event it follows from in `causation_id`, so one query on that column rebuilds what a message led to. Emit through the context and never write to a table without an event, or the chain breaks. Core already records these for every plugin:

| Event | Says |
| --- | --- |
| `bot.turn.requested`, then `.completed`, `.failed` or `.skipped` | Whether the bot answered, and why not |
| `bot.turn.resumed` | That an interrupted or waiting turn continued from its last checkpoint |
| `bot.tool.called` | Which tool ran, whether it writes outside Tanuki, and whether it completed, failed or was refused |
| `bot.approval.requested`, `bot.approval.decided` | Who had to approve a tool |
| `bot.reply.posted`, `bot.reply.failed` | Whether the answer arrived |
| `bot.notice.requested`, then `.posted` or `.failed` | What a person was told when something went wrong |
| `bot.operation.blocked`, `tanuki.hook.failed` | Which hook stopped, and why |
| `tanuki.hook.recovered` | Which hook failed first and then succeeded, after how many attempts and which error |

A hook that runs without emitting anything leaves no event. While a hook is still retrying, only logs and traces show it.

## Receiving messages from a chat service

- **Credentials.** Make the service an `IntegrationPlugin` when an admin pastes a token for each bot. Core then stores, seals and checks it. Keep your own tables only when the service creates its credentials itself, as Slack does when it installs an app.
- **Webhook.** A plugin has one address, `POST /events/<plugin>`. Put the bot's ID in the query string when each bot needs its own. In `receive`, use `self.inject` with a provider that takes `BotRegistryDep` and `ConnectionResolverDep`. Find the bot, call `unsealed` and pass the entry for your plugin to `active_connection`.
- **One bot per account.** A connection can be assigned to several bots. When the service allows one receiver per token, refuse the second in a hook on `BotConnectionAssigned`.
- **People.** Return a `VerifiedIdentity` from `initiator` only when the service vouches for the email address. Otherwise let people link their account from the dashboard. `SecretSeal.seal` makes the link's code, and `open` with `max_age` refuses an old one.
- **Repeats.** Give each event a `key` built from the service's message ID.
- **Exposure.** Add the plugin to `ingress.eventPlugins` in the Helm chart. Other public addresses go in `ingress.publicPaths`.

## Doing work for another plugin

A plugin that needs optional work done emits a request event and never learns who does it. The plugin that does the work lists the event in `handles` and declares a hook for it.

```python
class ReviewPlugin(Plugin):
    name = "review"
    handles = (WorkflowReviewRequested,)

    @hook(WorkflowReviewRequested, name="review")
    async def review(self, event: WorkflowReviewRequested, context: HookContext) -> None: ...
```

The plugin that asks checks `WorkflowReviewRequested in registry.handled` when the answer changes what it does, as Workflows does to decide whether a draft has to wait. Registration fails if two plugins handle the same request or if one lists a request without a hook for it.

## Extending workflows

- An event can start a workflow unless it sets `starts_workflows = False`. Turn it off for bookkeeping events.
- A `TurnSource` whose turns are Tanuki's own work, such as workflow steps, sets `internal = True`. Their outcomes start nothing and their subscriptions stay out of the workflow list.
- An event that fires on a timer subclasses `TimedTrigger`. Workflows offers timers when a registered plugin declares one.
- Workflows and Schedules emit `WorkflowReviewRequested` and `TimerReviewRequested` before something a bot wrote goes live. A plugin that lists them in `handles` and hooks them becomes the reviewer, and drafts then wait for it. [Maintenance](automation/maintenance/README.md) is the bundled one.
- When a hook moves to another plugin, list the old owner in `previous_names` so queued work still finds it.

## Using the workspace

The workspace belongs to the worker. A tool marked `requires_workspace=True` calls `context.files.read(path=..., limit=...)` and `context.files.write(path=..., data=...)`. Core asks the worker that holds the turn. The worker keeps every path inside the bot's workspace. A failure raises `WorkspaceFileError`. Bots without a file or shell tool have no workspace, and Core omits these tools for them.

To put files in place before the model starts, set `PluginTurn.prepare` to a function that receives the workspace. It can return instructions, such as which files could not be saved. When a turn resumes, `prepare` runs again and keeps files that already exist. The [Slack plugin](integrations/slack/plugin.py) saves message attachments this way.

## Tool permissions

Plugin tools start **denied**. A plugin can request access and suggest a default. Only a bot owner can grant access in **Permissions**. The tab reads the same catalog as Core and shows connected integrations. Replacing a connection, changing its credentials or updating the assignment invalidates its grants. Review and grant the tools again after a change.

Core checks the registered plugin and tool, bot grant, current connection version, participant role, argument limits and any resource scope before dispatch. A managed turn can wait for approval. Core repeats the checks and compares the final arguments with the approved request before execution. [Direct MCP clients](../tools/README.md) need an additional explicit client grant. Direct clients and automatic workflow deliveries cannot use tools that require interactive approval.

Owners can require exact string values or a prefix on any top-level text argument under **Bot limits**. All limits must match. The API exposes the catalog at `GET /bots/{name}/permissions`. For example, send this body to `PUT /bots/{name}/permissions/example_list_issues` to allow the tool for one repository.

```json
{"decision":"allow","constraints":[{"argument":"repo","values":["frontend"]}]}
```

Omitting `constraints` preserves existing limits. An empty list clears the owner's limits. Deployment and connection restrictions still apply.

## Third-party MCP integrations

Run third-party code outside Core. Set `TANUKI_MCP_SERVERS` in the deployment to a JSON array of approved HTTPS endpoints and their tool declarations. Use a unique plugin name and upstream tool names without the server prefix.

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

## Trusted Python extensions

Only bundled Python plugins load by name, through the entry points in Core's `pyproject.toml`. Run `uv sync --all-packages --all-extras` after adding one. An application can explicitly call `Tanuki.register` with trusted Python code. That code runs with the privileges of Core, including access to its process, database and secrets. Never load untrusted Python extensions into Core.

Publish a local tool class's declarations with `permissions = ExampleTool.permissions`. Use `ToolPermission` for upstream names and supply matching servers through `PluginTurn.servers`. The [gateway](../lib/mcp/gateway.py) discovers schemas over Streamable HTTP. Duplicate tool names are rejected. Use `external_write=False` only for reads or transactional operations.

Use `PluginTurn.requirements` to supply schemas, fixed arguments, allowed values, resource lookups, subscription requirements and event receipts. The adapter supplies provider facts such as an issue's immutable ID and project. [Core](../lib/policy/governance.py) evaluates the requirements against the owner's grant and the current request. A receipt converts a successful result into a domain event in the tool transaction.

## Integration audit

Prefer the official MCP tool when the upstream identity, scope and result fit. Use the provider API when Tanuki needs additional checks, delivery guarantees or events.

| Integration | What the gateway handles or could replace | What stays in Tanuki |
| --- | --- | --- |
| [GitHub](https://github.com/github/github-mcp-server) | Reads, comments, branches, pull requests and reviews use the official server. | App authentication, event receipts and an [atomic GraphQL commit](integrations/github/README.md) with expected head and deletions. |
| [Linear](https://linear.app/docs/mcp) | Declared reads use the read-only server. | Write checks for teams and shared connections, bot attribution and delivery receipts. |
| [Datadog](https://docs.datadoghq.com/mcp_server/) | Log and trace searches overlap. Verify [authentication](https://docs.datadoghq.com/mcp_server/setup/) and service filtering before switching. | Bounded summaries scoped to configured services and workflow simulation. |
| [Sentry](https://github.com/getsentry/toolkit/blob/main/plugins/sentry-mcp/agents/sentry-mcp.md) | Issue queries and notes overlap. An issue ID alone does not prove project access. | Resolve project membership, receive webhooks and emit write events. |
| [Slack](https://docs.slack.dev/ai/slack-mcp-server/) | Posting messages and sharing files overlap. | Per-bot app identity, signed ingress, thread routing and durable delivery. |
| [Google Drive](https://developers.google.com/workspace/guides/mcp-server-tools) | File operations overlap. Check service-account support and shared drive scope before switching. | Drive restrictions, watches, change events and document processing. |
| [AWS](https://docs.aws.amazon.com/agent-toolkit/latest/userguide/mcp-server.html) | An IAM-authenticated server could provide API operations. The existing plugin only assumes roles. | Role selection and credential lifetime. Remote shells receive no STS credentials from Core. |

The browser plugin manages a browser session. Automation, memory and skills operate on Tanuki state. None of these plugins supplies an upstream MCP server.

## Usage reporting

Core owns [telemetry](../../../runtime/README.md#telemetry). Harnesses return usage data with their results.
