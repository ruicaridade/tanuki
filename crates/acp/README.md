# Tanuki in ACP editors

`tanuki-acp` puts your bots in T3 Code, Zed and other apps that speak the [Agent Client Protocol](https://agentclientprotocol.com). Each thread is a conversation with one bot, and you pick the bot where the app lists models.

## Set up

1. Enable the [agent access](../../plugins/interfaces/agent_access/README.md) plugin on your Tanuki server.
2. Get `tanuki-acp` from the Linux x64 archive of a [release](https://github.com/ruicaridade/tanuki/releases), or run `cargo install --locked --path crates/acp` in a checkout.
3. Create a token on the dashboard's **Agent access** page. Tick **Can answer approvals** to approve a bot's actions in the app.
4. Add the command to your app, with its full path and these variables:

| Variable | Value |
| --- | --- |
| `TANUKI_URL` | The address of your Tanuki server, over HTTPS or loopback |
| `TANUKI_TOKEN` | The token |
| `TANUKI_BOT` | Optional. The bot that new threads start with. |

In T3 Code, open **Settings → Providers → Add provider → Show more → Local ACP command**.

## Approvals

When a bot needs an approval, the app shows its own permission prompt with the bot, the tool and its arguments. The bot can be one that yours [handed work to](../core/README.md#hand-work-to-other-bots). A mode that approves everything, such as full access in T3 Code, approves these too. With a token that can't answer approvals, the thread links to the dashboard instead.

## Limits

- Bots work in their own workspace. They don't see the project folder, and they don't get the MCP servers set up in the app.
- You see what a bot writes and the tools it uses as it works. Bots that run on Bedrock show each message once it is complete.
- Stopping a thread stops the bot, along with anything else waiting in that conversation. What it already did stays done.
- Use the adapter with a Tanuki server of the same version or newer.
- Bots take text, files the app adds as text, and links. They don't take images.
- Each bot keeps its own conversation. Switching bots in a thread doesn't carry over what was said.

`tanuki-acp` remembers which bot each thread uses in `$XDG_STATE_HOME/tanuki-acp`, or `~/.local/state/tanuki-acp`. It writes logs to standard error. Set `RUST_LOG` to change the level, which is `warn` by default.
