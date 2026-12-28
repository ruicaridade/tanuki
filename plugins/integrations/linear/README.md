# Linear

Turn Linear on in the dashboard, or list `linear` in `TANUKI_PLUGINS`. It runs as [a program of its own](../../README.md#a-plugin-as-its-own-program). Create a connection with a dedicated Linear OAuth app’s client ID and secret, then assign it to a bot. Use one app per connection to avoid token conflicts between scopes.

Connections default to read-only. Turn off `read_only` to allow issue creation, updates and comments. Set `teams` on the bot to restrict writes by team key. Omitting it allows writes to every team the app can reach.

Bots read through Linear's own MCP server and write through its GraphQL API, with the documents in [`graphql/`](graphql). A bot can write only when it is the only bot on its connection, because Linear shows every change under the app. Set `TANUKI_PUBLIC_URL` so Linear can show the bot's avatar next to what it writes.
