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
| `pools` | required | Each pool's `token`, `models` and optional `placement` |
| `minimum` | none | The isolation that every turn on this runtime needs |

All runtimes share one memory budget for the files that Core moves between workers and other services. A file counts until Core is done with it, and the rest wait until there is room. Set it in bytes with `TANUKI_RUNTIME_TRANSFER_BYTES`. It defaults to 268435456, which is 256 MiB, and can't be less than 100000000, the largest file. Each runtime also has 64 MiB for large worker events, so files never delay them.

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

Each harness registered this way gets its own budget of 256 MiB. To share or change it, create a `TransferBudget` and pass a clone to each `RemoteHarness::with_budget`.

In code the harness is `Rig`, `Claude` or `Codex`; `Rig` is stored and sent as `pydantic-ai`. See the [worker](../../../crates/worker/README.md) for the matching worker commands.

## Runtime names

Register one plugin per independently selectable runtime. The plugin name is the prefix of the bot's model ID and the route for worker claims, events, MCP and admin controls. Its default name comes from the harness: `bedrock`, `claude` or `codex`. Set `name` on `RuntimeSettings` to override it. Each pool needs a distinct token. Additional `pools` on one plugin share the same model prefix and compete for eligible turns. A free worker takes the oldest turn of whoever has the fewest turns running. Core waits for a worker on the selected runtime even if another runtime advertises the same model.

Core and workers must use the same protocol version. When upgrading to version 7, let running turns finish, then update Core, workers and Protocol together. Core refuses claims from workers on another version. When upgrading from version 1, also replace `remote:` in bot and default model IDs with `bedrock:` or your configured runtime name. Set the worker harness to `pydantic-ai` and start new sessions. A saved session belongs to both the selected runtime and its harness.

## Worker connections

A worker posts its registration to `/plugins/{runtime}/claim` and long polls for one assignment. The assignment carries two bearer credentials for that execution:

- `lease` opens `/plugins/{runtime}/{execution}/events` and `/plugins/{runtime}/{execution}/files`. Only the worker uses it.
- `tools_token` opens `/plugins/{runtime}/{execution}/mcp`. The worker gives it to the model's process, which can call the turn's tools with it and nothing else.

Use TLS outside loopback. The assignment excludes database credentials and plugin secrets.

For a client acting directly as a user, see [direct MCP clients](../../../crates/core/README.md#direct-mcp-clients).

## Workspace files

Core reads and writes workspace files for messages that carry files and for tools such as Drive transfers. The worker opens every connection.

1. When an assignment sets `workspace`, the worker opens it and long polls `POST /plugins/{runtime}/{execution}/files`.
2. The worker sends a `ready` event. Core writes any files the turn starts with, then acknowledges with extra instructions for the model.
3. For a write, the worker downloads the bytes from `GET .../files/{identifier}`. For a read, it uploads them with `PUT .../files/{identifier}`.
4. The next poll carries the outcome. Core repeats a request until the worker answers it, for up to 120 seconds.

A file can be up to 100 MB, and an upload no larger than the size Core asked for. Allow bodies of that size on the worker routes in your ingress. The worker refuses paths and symbolic links that lead outside the workspace.

## Code

| Module | Responsibility |
| --- | --- |
| [`lib.rs`](src/lib.rs) | Declares the plugin and follows one turn from dispatch to result. |
| [`settings.rs`](src/settings.rs) | Describes a runtime and its pools, and refuses a combination that can't work. |
| [`routes.rs`](src/routes.rs) | Turns HTTP requests into calls on the types below. |
| [`credential.rs`](src/credential.rs) | Reads and compares bearer tokens. |
| [`budget.rs`](src/budget.rs) | Limits the memory that transfers use at once. |
| [`dispatcher.rs`](src/dispatcher.rs) | Knows the workers and matches them to waiting turns. Handles draining and revoking. |
| [`lease.rs`](src/lease.rs) | Joins one turn to one worker: its credentials, assignment, inbox, files and approval wait. |
| [`turn.rs`](src/turn.rs) | Assigns the turn and answers the worker's events until it finishes. |
| [`calls.rs`](src/calls.rs) | Answers the worker's MCP requests, waiting for approvals. |
| [`files.rs`](src/files.rs) | Passes workspace files between Core and the worker. |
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
- A built-in tool call that was running on the worker, such as a shell command or a subagent, isn't repeated. The model is told that it may have run and should check first.
- Files and processes in the workspace survive only if the workspace plugin keeps them. The model is told that they may be missing.

A harness reports `failed` when trying again cannot help, as for a rejected request or a spent request limit. That ends the turn at once, as does the time limit.

### Claude Code and Codex turns

The provider's client owns the loop, so these workers send no checkpoints. Core reserves the whole turn as one external operation. An interruption fails the turn for reconciliation.

### Shutdown

On SIGTERM Core stops assigning turns and keeps serving workers until the claimed turns finish, for up to 8.5 minutes. Rig turns waiting for an approval don't hold it back. Core then closes its connections. Unfinished Rig turns resume at the next start. A second SIGTERM skips the wait.

## Controls

Managed MCP calls can wait for approval within the turn deadline. A native client's own deadline can end the wait sooner. The Rig worker reserves requests through core. It also reports what each request cost, so core stops a bot that reached its spending limit. The request that crosses the limit still finishes. A model without a [known price](../../../crates/worker/README.md#prices) can't be limited in dollars, and its turn stops after the first request. Native workers can't report requests as they happen, so a bot on one refuses every turn while any limit is set.

See [worker deployment](../../../charts/tanuki/README.md) for draining and revoking a worker.
