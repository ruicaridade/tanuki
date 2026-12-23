# Chat

Enable `chat` to give users private threads with bots they can access. Send `text` to `POST /plugins/chat/bots/{name}/threads`. Omit `thread_id` to start a conversation or supply it to continue one. The response acknowledges the message before the bot finishes.

Use `GET /plugins/chat/threads` to find active threads. Read a thread with `GET /plugins/chat/bots/{name}/threads/{thread_id}`. A thread starts as `working`. Pending tool approvals set `awaiting_approval` while the turn is running. A bot that needs a reply ends its answer with `[NEEDS_INPUT]` on a separate line. Chat hides the marker and shows `needs_input` until the user responds or settles the thread.

Send a `PATCH` to the thread with `acknowledge_message_id` set to its `last_message_id` to clear `done` or `failed` to `idle`. Acknowledging an older message leaves a newer result untouched.

Use the same endpoint to rename a thread with `title`, settle it with `archived: true` or restore it with `archived: false`. Find settled threads with `GET /plugins/chat/threads?archived=true` and count them with `GET /plugins/chat/threads/settled-count`.

Every minute, Chat settles up to 200 idle, done or failed threads after 48 hours without activity. A reply or a restore restarts the clock. Working threads cannot be settled.
