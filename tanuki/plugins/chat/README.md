# Chat

Enable `chat` to give users conversation threads with bots they can access. Send `text` to `POST /plugins/chat/bots/{name}/threads`. Omit `thread_id` to start a conversation or supply it to continue one. The response acknowledges the message before the bot finishes.

Use `GET /plugins/chat/threads` to find threads. Read a thread with `GET /plugins/chat/bots/{name}/threads/{thread_id}` or use `PATCH` on the same path to change its title or archive it.
