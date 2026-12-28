# Telegram

Turn Telegram on in the dashboard, or list `telegram` in `TANUKI_PLUGINS`, to let people talk to a bot in private chats and groups. It runs as [a program of its own](../../README.md).

## Connect a bot

Tanuki asks Telegram for new messages, so it needs no public address.

1. Send `/newbot` to [@BotFather](https://t.me/BotFather) in Telegram and copy the token. Create one Telegram bot for each Tanuki bot.
2. In Tanuki, create a Telegram connection with the token and assign it to the bot. Telegram's section under **Channels** shows the bot's username, or why it isn't working.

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

- Telegram keeps messages for 24 hours, so a bot answers what people wrote while Tanuki was down for less than that.
- Only one program can receive a bot's messages. Tanuki removes a webhook that the bot still has, and keeps the messages waiting there. When another program asks Telegram for them too, the bot's state says so.
- Tanuki tries a bot with a problem again every minute, and at once when its connection changes.
- Without `TANUKI_PUBLIC_URL`, everything works. The bot then tells strangers to sign in to Tanuki without saying where.
- After going back to a release with webhooks, unassign each Telegram connection and assign it again, or its bot receives nothing. Take `telegram` out of `ingress.eventPlugins` and `/events/telegram` out of your proxy only once nobody will go back.
- Replies are sent as [rich messages](https://core.telegram.org/bots/api#sendrichmessage). When Telegram refuses the formatting, Tanuki sends plain text, split as needed.

| File | Holds |
| --- | --- |
| [`plugin.json`](plugin.json) | What Tanuki knows without starting the program: events, hooks, routes, the permission and the connection's form |
| [`lib.rs`](src/lib.rs) | The plugin, and what each hook does. Some hooks and the event `telegram.webhook.requested` keep the names they had with webhooks, because they are stored |
| [`connection.rs`](src/connection.rs) | The token |
| [`listening.rs`](src/listening.rs) | One poller for each connected bot |
| [`poller.rs`](src/poller.rs) | Asking Telegram for messages, and what happens when it refuses |
| [`connector.rs`](src/connector.rs) | A bot's account and problem, and the default subscription |
| [`intake.rs`](src/intake.rs), [`wire.rs`](src/wire.rs) | Turning an update into an event |
| [`accounts.rs`](src/accounts.rs) | Linking Telegram accounts to people |
| [`messenger.rs`](src/messenger.rs), [`api.rs`](src/api.rs) | Replies, notices, the typing sign and the calls to Telegram |
| [`routes.rs`](src/routes.rs), [`web.rs`](src/web.rs) | The dashboard's requests |

The bot's token goes only to `api.telegram.org`. The client follows no redirects, because one would carry the token to another host. To use a [local Bot API server](https://core.telegram.org/bots/api#using-a-local-bot-api-server), build a program of your own that serves `Telegram::at("https://…")?`.
