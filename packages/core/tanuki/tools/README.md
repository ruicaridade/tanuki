# External tool access over MCP

An MCP client can list and call Tanuki tools through `POST /mcp` without running a model in Tanuki. The endpoint uses stateless Streamable HTTP.

## Grant access

Set `TanukiSettings.mcp_grants` or supply a JSON array in `TANUKI_MCP_GRANTS`. Each grant needs four fields.

| Field | Value |
| --- | --- |
| `token` | A unique random bearer token of at least 32 characters |
| `user_id` | An existing Tanuki user's UUID |
| `bot` | The bot's name |
| `tools` | An explicit list of allowed tool names |

Keep tokens in deployment secrets. Send the token in the `Authorization` header as `Bearer <token>`. Use HTTPS outside loopback. Tanuki rejects requests with an `Origin` header.

## Check the grant

Start with `geppetto` and `["list_bots", "list_models"]`. Call `tools/list` to see which tools the user can access. Tanuki checks permissions on every request and runs integrations under the bot's assigned accounts. Plugin tools also require an explicit [bot permission](../plugins/README.md#tool-permissions). Paused bots and tools requiring turn approval are unavailable.

A deployment without a model provider can serve tools. Its new built-in bot needs a provider before it can run a turn.
