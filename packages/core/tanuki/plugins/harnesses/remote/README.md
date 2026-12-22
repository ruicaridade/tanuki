# Remote harness

Register a pool with the models it serves and a dedicated secret of at least 32 characters. Configured models remain in the catalogue while workers are offline.

See [runtime setup](../../../../../runtime/README.md) for PydanticAI, Claude Code and Codex registration and worker commands.

## Runtime names

Register one plugin per independently selectable runtime. The plugin name is the prefix of the bot's model ID and the route for worker claims, events, MCP and admin controls. Set `name=` to override the default. Each pool needs a distinct token. Additional pools on one plugin share the same model prefix and compete for eligible turns. Core waits for a worker on the selected runtime even if another runtime advertises the same model.

Core and workers must use the same protocol version. When upgrading to version 3, let running turns finish, then update Core, workers and Protocol together. Core refuses claims from version 2 workers. When upgrading from version 1, also replace `remote:` in bot and default model IDs with `bedrock:` or your configured runtime name. Set the worker harness to `pydantic-ai` and start new sessions. A saved session belongs to both the selected runtime and its harness.

## Worker connections

A worker posts its registration to `/plugins/{runtime}/claim` and long polls for one assignment. Core issues a bearer credential scoped to that execution's `/plugins/{runtime}/{execution}/events` and `/plugins/{runtime}/{execution}/mcp` routes. Use TLS outside loopback. The assignment excludes database credentials and plugin secrets.

For a client acting directly as a user, see [external tool access](../../../tools/README.md).

## Recovery

Core serializes callbacks in the original turn workflow. Retry interrupted event submissions with the same sequence and payload. Core deduplicates steering and MCP calls within an assignment and retains the last 256 completion acknowledgements in memory.

A single core replica owns live leases. A completed checkpoint can restore the transcript and participants after a restart.

### PydanticAI turns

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

On SIGTERM Core stops assigning turns and keeps serving workers until the claimed turns finish, for up to 8.5 minutes. PydanticAI turns waiting for an approval don't hold it back. Core then closes its connections. Unfinished PydanticAI turns resume at the next start. A second SIGTERM skips the wait. The server must install its SIGTERM handler before the application starts, as Uvicorn does.

## Controls

Managed MCP calls can wait for approval within the turn deadline. A native client's own deadline can end the wait sooner. The PydanticAI worker reserves requests through core. Native workers reject request limits. All workers reject dollar limits until provider-specific pricing is available.

See [worker deployment](../../../../../../charts/tanuki/README.md) for draining and revoking a worker.
