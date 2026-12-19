# Linear

Install `tanuki[linear]` and enable `linear`. Create a connection with a dedicated Linear OAuth app’s client ID and secret, then assign it to a bot. Use one app per connection to avoid token conflicts between scopes.

Connections default to read-only. Turn off `read_only` to allow issue creation, updates and comments. Set `teams` on the bot to restrict writes by team key. Omitting it allows writes to every team the app can reach.
