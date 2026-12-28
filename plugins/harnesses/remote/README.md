# Remote harness

Register a runtime with a name and a pool, whose secret has at least 32 characters. Its workers say which models they offer when they connect. Core stores the list, so admins can [create models](../../../crates/core/README.md#models) from it while the workers are offline.

The default server reads its runtimes from `TANUKI_RUNTIMES`, a JSON array. It holds secrets, so supply it from a secret store.

```json
[
  {
    "name": "bedrock",
    "pools": [{ "token": "a-secret-of-at-least-32-characters" }]
  }
]
```

| Field | Default | Meaning |
| --- | --- | --- |
| `name` | required | The [runtime name](#runtime-names) |
| `pools` | required | Each pool's `token`. Add `models`, a list of model IDs, to allow only those. They are then listed before a worker connects |
| `minimum` | none | The isolation that every turn on this runtime needs, as in `{"computer": "vm"}`. `computer` is `any`, `sandbox` or `vm`, and `network` is `any` or `offline` |

A server with its own `main` reads the same variable with `RemoteHarness::from_env`:

```rust
let runtimes = RemoteHarness::from_env()?;
runtimes.into_iter().fold(Tanuki::from_env()?, Tanuki::plugin).run().await
```

It can also register them in code:

```rust
let workers = RuntimePool::new(token).only(["example.model-v1"]);

Tanuki::from_env()?
    .plugin(RemoteHarness::new(RuntimeSettings::new("bedrock", workers))?)
    .run()
    .await
```

The [worker](../../../crates/worker/README.md#models) describes its models. Workers that share a token must offer the same ones, because the last to connect decides the pool's list.

## Runtime names

Register one plugin per independently selectable runtime. The plugin name is the provider that admins pick when they create a model, and the route for worker claims, events, MCP and admin controls. Each pool needs a distinct token. Additional `pools` on one plugin share the same provider name and compete for eligible turns. A free worker takes the oldest turn of whoever has the fewest turns running. Core waits for a worker on the selected runtime even if another runtime advertises the same model.

Core and workers must use the same protocol version. When upgrading to version 10, update Core and workers together. When upgrading from before version 9, also give every entry of `TANUKI_RUNTIMES` a `name` and remove its `harness`, set `TANUKI_WORKER_PROVIDER` on every worker and remove `TANUKI_WORKER_HARNESS`, let running turns finish, then update Core, workers and Protocol together. Core refuses claims from workers on another version. When upgrading from version 1, also replace `remote:` in bot model IDs with your runtime name. Start new sessions. A saved session belongs to the selected runtime. Conversations that Claude Code or Codex kept on a bot's computer start over.

## Worker connections

A worker posts its registration to `/plugins/{runtime}/claim` and long polls for one assignment. The assignment carries two bearer credentials for that execution, and neither leaves the worker:

- `lease` opens `/plugins/{runtime}/{execution}/events` and `/plugins/{runtime}/{execution}/computer`.
- `tools_token` opens `/plugins/{runtime}/{execution}/mcp`, where the worker calls the turn's tools.

Use TLS outside loopback. The assignment excludes database credentials and plugin secrets.

For a client acting directly as a user, see [direct MCP clients](../../../crates/core/README.md#direct-mcp-clients).

## Bot accounts

A worker whose provider uses [accounts](../../../crates/worker/README.md#providers-with-accounts) says so in its registration. A bot on that runtime then needs a login before it takes a turn, and the person who writes to it is told when it has none.

| Route | Who | What it does |
| --- | --- | --- |
| `GET /plugins/{runtime}/bots/{name}/account` | Anyone who can use the bot | Says whether the bot is signed in. Its owner also sees the link and the code of a sign-in |
| `POST` | The owner | Starts a sign-in with one of the offered methods |
| `PUT` | The owner | Passes on the code from the sign-in page |
| `DELETE` | The owner | Cancels a sign-in or signs out |

The worker asks for work at `POST /plugins/{runtime}/accounts/claim` and reports to `POST /plugins/{runtime}/accounts/tasks/{id}` every two seconds, with its pool's token. Both name the workers of that process. Core refuses with `403` when one of them was revoked, and with `409` until one of them has asked for a turn. A report that gets `404` was cancelled. A sign-out that failed stays open, tells the owner so and is claimed again after a minute.

Core stores the state of each account in `remote_accounts`, and the link and codes only until the sign-in ends. It never receives the login. The logins are on the worker's disk, so give such a runtime one worker.

## The bot's computer

A turn's files and commands live on [the bot's computer](../../infrastructure/computers/README.md). The worker reaches it through Core, which checks the lease and forwards only the requests that the computer's program knows.

1. `POST /plugins/{runtime}/{execution}/computer` asks for the computer and answers `ready`, `starting`, `waiting` or `refused` with a reason. The worker sends it when the bot first uses a file or a command. A turn that starts with files waits for the computer before a worker gets it.
2. `/plugins/{runtime}/{execution}/computer/{path}` passes a request on: starting, reading and stopping commands, and reading and writing files.

A request from a worker can be up to 32 MiB, so allow bodies of that size on the worker routes in your ingress. Those above 1 MiB share 64 MiB of memory per runtime and wait for room. Core itself can move files of up to 100 MB to and from a computer, as for attachments.

## Code

| Module | Responsibility |
| --- | --- |
| [`lib.rs`](src/lib.rs) | Declares the plugin and follows one turn from dispatch to result. |
| [`settings.rs`](src/settings.rs) | Describes a runtime and its pools, and refuses a combination that can't work. |
| [`routes.rs`](src/routes.rs) | Turns HTTP requests into calls on the types below. |
| [`credential.rs`](src/credential.rs) | Reads and compares bearer tokens. |
| [`dispatcher.rs`](src/dispatcher.rs) | Knows the workers and matches them to waiting turns. Handles draining and revoking. |
| [`lease.rs`](src/lease.rs) | Joins one turn to one worker: its credentials, assignment, inbox and approval wait. |
| [`turn.rs`](src/turn.rs) | Assigns the turn and answers the worker's events until it finishes. |
| [`calls.rs`](src/calls.rs) | Answers the worker's MCP requests, waiting for approvals. |
| [`preparation.rs`](src/preparation.rs) | Waits for the bot's computer and saves the files that the turn starts with. |
| [`record.rs`](src/record.rs) | Saves the turn's progress and restores it after an interruption. |
| [`accounts.rs`](src/accounts.rs) | Relays a bot's sign-in between its owner and the worker. |
| [`receipts.rs`](src/receipts.rs) | Recognizes repeated events, so each one takes effect once. |
| [`skills.rs`](src/skills.rs) | Bundles the turn's skills for the worker. |

## Recovery

Core serializes callbacks in the original turn workflow. Retry interrupted event submissions with the same sequence and payload. Core remembers the last 64 events of a turn. Core deduplicates steering and MCP calls within an assignment and retains the last 256 completion acknowledgements in memory.

A single core replica owns live leases. A completed checkpoint can restore the transcript and participants after a restart.

The worker sends a `checkpoint` event before each model request and after each response that calls tools. It waits for the acknowledgement before continuing. Core stores the state with the turn and never reads it. If Core restarts, the worker reports `interrupted` or 45 seconds pass without a message, Core offers the turn again with the latest checkpoint in `resume`. Any compatible worker can claim it. The turn uses the ordinary hook retry delays and each attempt gets the full time limit.

- A model request without a saved response runs again.
- A Tanuki tool call with a recorded result returns that result. Core matches it by the model's tool call ID, which the worker sends as `tanuki/callId` in the MCP request's `_meta`. A pending or decided approval is matched the same way.
- An external write that started without a recorded result fails the turn for reconciliation. Core never repeats it.
- A built-in tool call that was running, such as a shell command or a subagent, isn't repeated. The model is told that it may have run and should check first.
- Files on the bot's computer survive. A command that was running may have been stopped, and the model is told to check.

A worker reports `failed` when trying again cannot help, as for a rejected request or a spent request limit. That ends the turn at once, as does the time limit. A `reason` in that report is shown to the person who asked.

### Shutdown

On SIGTERM Core stops assigning turns and keeps serving workers until the claimed turns finish, for up to 8.5 minutes. Turns waiting for an approval don't hold it back. Core then closes its connections. Unfinished turns resume at the next start. A second SIGTERM skips the wait.

## Controls

Managed MCP calls can wait for approval within the turn deadline. The worker reserves requests through core. It also reports what each request cost, so core stops a bot that reached its spending limit. The request that crosses the limit still finishes. A model without a [known price](../../../crates/worker/README.md#prices) can't be limited in dollars, and its turn stops after the first request.

See [worker deployment](../../../deploy/helm/tanuki/README.md) for draining and revoking a worker.
