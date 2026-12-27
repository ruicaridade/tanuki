# Chat

Enable `chat` to give every bot one lasting thread that everyone who can use the bot shares, and to give each person a private one with it. Every [team](../../../crates/core/README.md#teams) has the same two, answered by its leader and separate from the leader's own.

| Route | What it does |
| --- | --- |
| `GET /plugins/chat/bots/{name}/thread` | Returns the `thread`, its latest 40 `messages`, newest first, and the `approvals` you can decide. Send the last message's `id` as `before` for older ones. `thread` is `null` until someone writes. |
| `POST /plugins/chat/bots/{name}/thread` | Sends `text`. The response acknowledges the message before the bot finishes. |
| `POST /plugins/chat/bots/{name}/thread/stop` | Stops the bot |
| `POST /plugins/chat/bots/{name}/thread/fresh` | Starts a new session in the same thread |

Each takes an `audience`, `shared` or `private`. For a team, name its leader in the path and send the team's name as `team`.

- **Shared.** Everyone who can use the bot reads the whole thread, including what was written before they got access. The bot sees who wrote each message, and can recall the thread in other conversations like a public channel. Anyone in it can stop the bot or start fresh.
- **Private.** Only you can open it, while you have access to the bot.
- **Writing while the bot works.** The message reaches the running turn, and `answered_by` names the message that started it. The bot can reply to it at once and go on working.
- **Starting fresh.** The bot no longer has the earlier messages in its context, but they stay in the thread. Each message has its `session_id`, so a change of it marks the place. You can't start fresh while the bot works.
- **A new leader.** When a team gets another leader, its threads start over with that bot.

A thread is `working` until every message has its outcome. A bot that needs a reply ends its last message with `[NEEDS_INPUT]` on a separate line. Chat hides the marker and shows `needs_input` until someone answers.

Each message lists the `replies` that its turn has sent so far, each with its own `id` and `occurred_at`. Sort them among the messages by time. Until the turn completes, a message also has its `activity`, the tools the bot used. A message also lists the `tasks` its team did for it, without those of bots you can't use.

Stopping makes the thread `idle`, marks the message `stopped` and refuses its approvals. A tool that already started still finishes, and what the bot did stays done.

## Previous chats

Chats from before threads were shared stay private and can only be read. `GET /plugins/chat/bots/{name}/previous-threads` lists yours, and `GET /plugins/chat/bots/{name}/previous-threads/{thread_id}` returns one.
