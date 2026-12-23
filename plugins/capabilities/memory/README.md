# Memory

Enable `memory` to keep raw conversation history and reply reactions after the model’s working context has been compacted. Bots can find messages with `search_memory` and inspect a thread with `read_conversation`. For structured queries, start with `describe_memory` and use `query_memory`.

A bot can search its public history from any conversation. Private messages are visible only within their original memory scope. When a public conversation becomes private, its history moves to the private scope with it. Any plugin can announce that with an event that is `VisibilityNarrowed`. A turn that is still running then is recorded as private too, and the conversation stays private from then on. Messages recorded before this was added move only if the event that requested their turn is still in the event log. The [messages endpoint](src/routes.rs) shows public history and the signed-in user’s private API history for that bot.
