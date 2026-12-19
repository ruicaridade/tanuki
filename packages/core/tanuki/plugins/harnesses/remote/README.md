# Remote harness

Register a pool with the models it serves and a dedicated secret of at least 32 characters. Configured models remain in the catalogue while workers are offline.

See [runtime setup](../../../../../runtime/README.md) for PydanticAI, Claude Code and Codex registration and worker commands.

## Worker connections

A worker posts its registration to `/plugins/remote/claim` and long polls for one assignment. Core issues a bearer credential scoped to that execution's `/plugins/remote/{execution}/events` and `/plugins/remote/{execution}/mcp` routes. Use TLS outside loopback. The assignment excludes database credentials and plugin secrets.

For a client acting directly as a user, see [external tool access](../../../tools/README.md).

## Recovery

Core serializes callbacks in the original turn workflow. Retry interrupted event submissions with the same sequence and payload. Core deduplicates steering and MCP calls within an assignment and retains the last 256 completion acknowledgements in memory.

A single core replica owns live leases. A completed checkpoint can restore the transcript and participants after a restart. Reconcile an interrupted dispatch with an unknown outcome before trying again.

## Controls

Managed MCP calls can wait for approval within the turn and client deadlines. The PydanticAI worker reserves requests through core. Native workers reject request limits. All workers reject dollar limits until provider-specific pricing is available.

See [worker deployment](../../../../../../charts/tanuki/README.md) for draining and revoking a worker.
