# iMessage

Turn iMessage on in the dashboard, or list `imessage` in `TANUKI_PLUGINS`, to let people text a bot in iMessage. It runs as [a program of its own](../../README.md#a-plugin-as-its-own-program). It goes through [Photon](https://photon.codes), which runs the phone lines, so Photon sees every message. This plugin uses Photon's 2.0 API, which is a preview.

## Connect a bot

1. Set `TANUKI_PUBLIC_URL` to an `https` address that Photon can reach, and let `/events/imessage` through your proxy without a sign-in. With the Helm chart, add `imessage` to `ingress.eventPlugins`.
2. In [Photon's dashboard](https://app.beta.photon.codes), create one project for each bot. Create an API key for it that can read and write the project and its platforms.
3. In Tanuki, create an iMessage connection with the key and the project's ID, which starts with `pho_prj_`. Assign it to the bot. Tanuki registers the webhook. The iMessage section under **Channels** says so if that didn't work.

The free plan covers 25 people for each project, on numbers shared with other projects. See [Photon's plans](https://photon.codes/docs/beta/plans-and-billing/plans.md).

## Link your number

1. Open **Channels** in the dashboard and enter the phone number or Apple Account email you send iMessages from. Photon gives you a number for the bot and counts you as one of the project's people.
2. Text that number the message Tanuki shows you, within 15 minutes. That proves the number is yours.

Once linked, you're known to every bot, but you still need a number from each. Numbers are personal: Photon drops messages from anyone it didn't assign to the project. To free a place, remove the person in Photon.

## What a bot does

- It answers every message in a private chat. Photon's shared numbers don't support groups, and this plugin ignores them.
- People have to text first. A bot can't start a conversation.
- A conversation lasts one day (UTC). With the `memory` plugin, the bot can look up earlier ones from the same chat.
- It reads text. It learns that a photo, voice message or file was attached, but can't open it. It ignores reactions.
- The permission `send_imessage` lets a bot write in a chat other than the one it's answering, as from a schedule. It starts denied, so an owner grants it under **Permissions**. Workflows can deliver to a chat too, with `<space_id>/<line_id>` as the target. Chats take text only.
- `list_channels` doesn't show a bot its other iMessage chats. Every chat is private to the person in it, so a bot can't learn about one from somewhere else. To have it write there, ask the bot in that chat for its address, which starts with `imessage:`, and pass that on.

## Good to know

- Tanuki checks the webhooks each time it starts and replaces one that Photon disabled. After fixing a problem, restart it or assign the connection again.
- After removing a connection, delete the webhook called Tanuki in Photon's dashboard.

| File | Holds |
| --- | --- |
| [`plugin.json`](plugin.json) | What Tanuki knows without starting the program: its events, hooks, routes, chat permission and the connection form |
| [`lib.rs`](src/lib.rs) | The plugin, and which code answers each of Tanuki's calls |
| [`connection.rs`](src/connection.rs) | The project's ID and key |
| [`connector.rs`](src/connector.rs) | Registering webhooks and the default subscription |
| [`intake.rs`](src/intake.rs), [`signature.rs`](src/signature.rs), [`wire.rs`](src/wire.rs) | Checking an event and turning it into Tanuki's own |
| [`accounts.rs`](src/accounts.rs), [`routes.rs`](src/routes.rs) | Linking numbers to people, and the dashboard's routes |
| [`messenger.rs`](src/messenger.rs), [`api.rs`](src/api.rs) | Replies, notices, the typing sign and the calls to Photon |

Tanuki may call a hook again when it lost the answer. A hook that deletes a row therefore stores its events with Tanuki first, under a key, and commits after that.
