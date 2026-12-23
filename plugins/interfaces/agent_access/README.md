# Agent access

Add `agent_access` to `TANUKI_PLUGINS` to let Claude Code, T3 Code or another MCP client message the bots you can use. Each person creates their own tokens.

## Connect a client

1. Open **Agent access** in the dashboard and create a token. Tanuki shows it once.
2. Run the command the dashboard gives you, or add the server to Claude Code yourself:

   ```sh
   claude mcp add --scope user --transport http tanuki https://tanuki.example.com/plugins/agent_access/mcp \
     --header "Authorization: Bearer <token>"
   ```

3. Ask the agent to message a bot, as in "ask geppetto which bots I have".

For any other client, add a Streamable HTTP server with that address and `Authorization` header. A proxy in front of Tanuki has to let `/plugins/agent_access/mcp` through without its own sign-in. Use HTTPS outside loopback.

## Tools

| Tool | What it does |
| --- | --- |
| `list_bots` | Lists the bots you can use |
| `message_bot` | Sends a bot a message and returns a `message_id` at once. Pass the `conversation_id` of an earlier answer to continue that conversation. |
| `read_reply` | Returns the answer, waiting up to 25 seconds. Call it again while the `status` is `pending`. |

When a bot needs an approval, `read_reply` returns `awaiting_approval` and, if `TANUKI_PUBLIC_URL` is set and the dashboard is enabled, the page where you can decide.

## What a token can do

- It works only at this MCP address. An agent can't use it to call Tanuki's API, create tokens or approve a bot's actions.
- An agent can ask a bot for anything you could ask in chat. If you can edit a bot, that includes changes the bot makes without an approval, such as to its own profile and skills.
- A message counts as yours. The bot checks your access, and each request spends your quota.
- Conversations are private to you.
- It lasts from 1 to 365 days, and each person can have 20. Tanuki stores only a hash.
- It keeps working until it expires or is revoked, even after your identity provider removes you. Revoke tokens and bot access when someone leaves.
- Requests with an `Origin` header are refused.

## API

Signed-in people can manage their own tokens without the dashboard.

- `GET /plugins/agent_access/agent-tokens` lists them.
- `POST /plugins/agent_access/agent-tokens` takes a `name` and the number of `days`, and returns the token.
- `DELETE /plugins/agent_access/agent-tokens/{token_id}` revokes one.

To let a client call one bot's tools directly instead of messaging it, see [direct MCP clients](../../../crates/core/README.md#direct-mcp-clients).
