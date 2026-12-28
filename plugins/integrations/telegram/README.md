# Telegram

Turn Telegram on in the dashboard, or list `telegram` in `TANUKI_PLUGINS`, to let people talk to a bot in private chats and groups. It runs as [a program of its own](../../README.md#a-plugin-as-its-own-program).

## Connect a bot

1. Set `TANUKI_PUBLIC_URL` to an `https` address that Telegram can reach, and let `/events/telegram` through your proxy without a sign-in. With the Helm chart, add `telegram` to `ingress.eventPlugins`.
2. Send `/newbot` to [@BotFather](https://t.me/BotFather) in Telegram and copy the token. Create one Telegram bot for each Tanuki bot.
3. In Tanuki, create a Telegram connection with the token and assign it to the bot. Tanuki registers the webhook. Telegram's section under **Channels** shows the bot's username, or why it isn't working.

## Link your account

Telegram doesn't share an email address, so each person links their account once. Open **Channels** in the dashboard, choose **Link my account** next to a bot, open the link and press **Start**. The link works once, for 15 minutes. It covers every bot, and you still need access to a bot to use it.

Someone who hasn't linked an account gets a short explanation instead of an answer, at most once a minute. Tanuki doesn't store what they wrote.

## What a bot does

- In a private chat, it answers every message. In a group, it answers when someone mentions it or replies to it. Telegram shows a bot only those messages unless you turn off its privacy mode in @BotFather.
- A conversation lasts one day (UTC) in each chat or topic. With the `memory` plugin, the bot can look up earlier ones from the same chat.
- What is said in a chat stays private to that chat.
- It reads text and captions. It learns that a photo, voice message or file was attached, but can't open it. It ignores edited messages and other bots.
- The permission `send_telegram_message` lets a bot write in a chat other than the one it's answering, as from a schedule. It starts denied, so an owner grants it under **Permissions**. A bot can only write to people who have written to it. Workflows can deliver to a chat too, with its number as the target, or `<chat>/<topic>` for a topic. Chats take text only.
- `list_channels` doesn't show a bot its other Telegram chats. Every chat is private to the people in it, so a bot can't learn about one from somewhere else. To have it write there, ask the bot in that chat for its address, such as `telegram:-100123`, and pass that on.

## Good to know

- Tanuki registers the webhooks again each time it starts. After fixing a problem, restart it or assign the connection again.
- Removing the connection makes Tanuki refuse the bot's updates. Telegram keeps the webhook until you connect the token elsewhere or revoke it in @BotFather.
- Replies are sent as [rich messages](https://core.telegram.org/bots/api#sendrichmessage). When Telegram refuses the formatting, Tanuki sends plain text, split as needed.

| File | Holds |
| --- | --- |
| [`plugin.json`](plugin.json) | What Tanuki knows without starting the program: events, hooks, routes, the permission and the connection's form |
| [`lib.rs`](src/lib.rs) | The plugin, and what each hook does |
| [`connection.rs`](src/connection.rs) | The token, and the webhook secret derived from it |
| [`connector.rs`](src/connector.rs) | Registering webhooks and the default subscription |
| [`intake.rs`](src/intake.rs), [`wire.rs`](src/wire.rs) | Turning an update into an event |
| [`accounts.rs`](src/accounts.rs) | Linking Telegram accounts to people |
| [`messenger.rs`](src/messenger.rs), [`api.rs`](src/api.rs) | Replies, notices, the typing sign and the calls to Telegram |
| [`routes.rs`](src/routes.rs), [`web.rs`](src/web.rs) | The dashboard's requests |

The bot's token goes only to `api.telegram.org`. The client follows no redirects, because one would carry the token to another host. To use a [local Bot API server](https://core.telegram.org/bots/api#using-a-local-bot-api-server), build a program of your own that serves `Telegram::at("https://…")?`.
