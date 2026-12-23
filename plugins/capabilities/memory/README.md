# Memory

Enable `memory` to keep raw conversation history and reply reactions after the model’s working context has been compacted. Bots can find messages with `search_memory` and inspect a thread with `read_conversation`. For structured queries, start with `describe_memory` and use `query_memory`.

A bot can search its public history from any conversation. What tools were asked and returned in a public conversation is stored with the message but left out of everything a bot can search or read, because it may come from a service that not everyone can see. A private conversation keeps it. Results carry `said_by`, which names a person or a bot and is empty when Tanuki can't be sure. Private messages are visible only within their original memory scope. The [messages endpoint](src/routes.rs) shows public history and the signed-in user’s private API history for that bot.
