# Remote harness

Register a pool with the models it serves and a dedicated secret of at least 32 characters. Configured models remain in the catalogue while workers are offline.

The default server reads its runtimes from `TANUKI_RUNTIMES`, a JSON array. It holds secrets, so supply it from a secret store.

```json
[
  {
    "harness": "pydantic-ai",
    "pools": [{ "token": "a-secret-of-at-least-32-characters", "models": ["example.model-v1"] }]
  }
]
```

| Field | Default | Meaning |
| --- | --- | --- |
| `harness` | required | `pydantic-ai`, `claude` or `codex` |
| `name` | set by the harness | The [runtime name](#runtime-names) |
| `pools` | required | Each pool's `token` and `models` |
| `minimum` | none | The isolation that every turn on this runtime needs, as in `{"computer": "vm"}`. `computer` is `any`, `sandbox` or `vm`, and `network` is `any` or `offline` |

A server with its own `main` can register them in code instead:

```rust
let workers = RuntimePool::new(token, ["anthropic.claude-sonnet"]);

Tanuki::from_env()?
    .plugin(RemoteHarness::new(RuntimeSettings::new(HarnessKind::Rig, workers))?)
    .run()
    .await
```

The dashboard and the bots show a model by its ID unless you describe it. Pass a [`ModelChoice`](../../../crates/tanuki/src/plugin/catalog.rs) with a name, a summary and what it's best for to `describe`. Set `deprecated` on a model that only existing bots should keep.

```rust
RemoteHarness::new(RuntimeSettings::new(HarnessKind::Rig, workers))?.describe([ModelChoice {
    model_id: "anthropic.claude-sonnet".to_owned(),
    name: "Claude Sonnet".to_owned(),
    summary: "Good with tools and quick to answer.".to_owned(),
    best_for: "Most bots.".to_owned(),
    alternatives: Vec::new(),
    deprecated: false,
}])?
```

In code the harness is `Rig`, `Claude` or `Codex`; `Rig` is stored and sent as `pydantic-ai`. See the [worker](../../../crates/worker/README.md) for the matching worker commands.

## Runtime names

Register one plugin per independently selectable runtime. The plugin name is the prefix of the bot's model ID and the route for worker claims, events, MCP and admin controls. Its default name comes from the harness: `bedrock`, `claude` or `codex`. Set `name` on `RuntimeSettings` to override it. Each pool needs a distinct token. Additional `pools` on one plugin share the same model prefix and compete for eligible turns. A free worker takes the oldest turn of whoever has the fewest turns running. Core waits for a worker on the selected runtime even if another runtime advertises the same model.

Core and workers must use the same protocol version. When upgrading to version 8, let running turns finish, then update Core, workers and Protocol together. Core refuses claims from workers on another version. When upgrading from version 1, also replace `remote:` in bot and default model IDs with `bedrock:` or your configured runtime name. Set the worker harness to `pydantic-ai` and start new sessions. A saved session belongs to both the selected runtime and its harness.

## Worker connections

A worker posts its registration to `/plugins/{runtime}/claim` and long polls for one assignment. The assignment carries two bearer credentials for that execution, and neither leaves the worker:

- `lease` opens `/plugins/{runtime}/{execution}/events` and `/plugins/{runtime}/{execution}/computer`.
- `tools_token` opens `/plugins/{runtime}/{execution}/mcp`, where the worker calls the turn's tools.

Use TLS outside loopback. The assignment excludes database credentials and plugin secrets.

For a client acting directly as a user, see [direct MCP clients](../../../crates/core/README.md#direct-mcp-clients).

## The bot's computer

A turn's files and commands live on [the bot's computer](../../infrastructure/computers/README.md). The worker reaches it through Core, which checks the lease and forwards only the requests that the computer's program knows.

1. `POST /plugins/{runtime}/{execution}/computer` asks for the computer and answers `ready`, `starting`, `waiting` or `refused` with a reason. Rig sends it when the bot first uses a file or a command. A turn on Claude Code or Codex, or one that starts with files, waits for the computer before a worker gets it.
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
| [`receipts.rs`](src/receipts.rs) | Recognizes repeated events, so each one takes effect once. |
| [`skills.rs`](src/skills.rs) | Bundles the turn's skills for the worker. |

## Recovery

Core serializes callbacks in the original turn workflow. Retry interrupted event submissions with the same sequence and payload. Core remembers the last 64 events of a turn. Core deduplicates steering and MCP calls within an assignment and retains the last 256 completion acknowledgements in memory.

A single core replica owns live leases. A completed checkpoint can restore the transcript and participants after a restart.

### Rig turns

The worker sends a `checkpoint` event before each model request and after each response that calls tools. It waits for the acknowledgement before continuing. Core stores the state with the turn and never reads it. If Core restarts, the worker reports `interrupted` or 45 seconds pass without a message, Core offers the turn again with the latest checkpoint in `resume`. Any compatible worker can claim it. The turn uses the ordinary hook retry delays and each attempt gets the full time limit.

- A model request without a saved response runs again.
- A Tanuki tool call with a recorded result returns that result. Core matches it by the model's tool call ID, which the worker sends as `tanuki/callId` in the MCP request's `_meta`. A pending or decided approval is matched the same way.
- An external write that started without a recorded result fails the turn for reconciliation. Core never repeats it.
- A built-in tool call that was running, such as a shell command or a subagent, isn't repeated. The model is told that it may have run and should check first.
- Files on the bot's computer survive. A command that was running may have been stopped, and the model is told to check.

A harness reports `failed` when trying again cannot help, as for a rejected request or a spent request limit. That ends the turn at once, as does the time limit.

### Claude Code and Codex turns

The provider's client runs on the bot's computer and owns the loop, so these workers send no checkpoints. Core reserves the whole turn as one external operation. An interruption fails the turn for reconciliation, and Core never starts it again by itself.

The client can outlive the worker or Core that drove it. Nobody takes it over: Core tells the computer to stop the turn's processes when it releases the turn, the next driver of the same turn does so before it starts anything, and the computer stops a client by itself after a minute in which nobody asked about it. The next message continues the client's saved session.

### Shutdown

On SIGTERM Core stops assigning turns and keeps serving workers until the claimed turns finish, for up to 8.5 minutes. Rig turns waiting for an approval don't hold it back. Core then closes its connections. Unfinished Rig turns resume at the next start. A second SIGTERM skips the wait.

## Controls

Managed MCP calls can wait for approval within the turn deadline. A native client's own deadline can end the wait sooner. The Rig worker reserves requests through core. It also reports what each request cost, so core stops a bot that reached its spending limit. The request that crosses the limit still finishes. A model without a [known price](../../../crates/worker/README.md#prices) can't be limited in dollars, and its turn stops after the first request. Native workers can't report requests as they happen, so a bot on one refuses every turn while any limit is set.

See [worker deployment](../../../charts/tanuki/README.md) for draining and revoking a worker.
