# Memory

Enable `memory` to keep raw conversation history and reply reactions after the model’s working context has been compacted. Bots can find messages with `search_memory` and inspect a thread with `read_conversation`. For structured queries, start with `describe_memory` and use `query_memory`.

A bot can search its public history from any conversation. What tools were asked and returned in a public conversation is stored with the message but left out of everything a bot can search or read, because it may come from a service that not everyone can see. A private conversation keeps it. Results carry `said_by`, which names a person or a bot and is empty when Tanuki can't be sure. Private messages are visible only within their original memory scope. When a public conversation becomes private, its history moves to the private scope with it. Any plugin can announce that with an event that is `VisibilityNarrowed`. A turn that is still running then is recorded as private too, and the conversation stays private from then on. Messages recorded before this was added move only if the event that requested their turn is still in the event log. The [messages endpoint](src/routes.rs) shows public history and the signed-in user’s private API history for that bot.

## Facts about people

A bot keeps lasting facts about the people it talks to, such as preferences, tone of voice or role. It looks them up with `search_user_facts` and changes them with `save_user_fact` and `forget_user_fact`. Its instructions tell it to consider who it's talking to.

- A fact belongs to one bot and one person, with at most 100 at hand in a conversation. A bot can only use facts about the person it's talking to. When Tanuki doesn't know the person, or several people took part in the turn, the tools refuse.
- A fact follows the same visibility as messages. One learned in a private conversation never reaches a public one, and it becomes private when its conversation does.
- People see and remove what a bot knows about them in the bot's **Memory** tab, or with `GET` and `DELETE /plugins/memory/bots/{name}/facts`.
- Deleting a bot deletes its facts.
