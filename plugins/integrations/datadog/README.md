# Datadog

Turn Datadog on in the dashboard, or list `datadog` in `TANUKI_PLUGINS`. It runs as [a program of its own](../../README.md#a-plugin-as-its-own-program). Create a connection with the organization’s site, API key and a read-only application key, then assign it to a bot.

The bot can query logs, metrics, traces, monitors and Error Tracking. A bot’s default service narrows searches unless it names a different service. Use the application key’s permissions to control access. [`plugin.json`](plugin.json) lists the tools and the settings of a connection and a bot.

| File | Holds |
| --- | --- |
| [`plugin.json`](plugin.json) | What Tanuki knows without starting the program: its tools, and the forms an admin fills in |
| [`lib.rs`](src/lib.rs) | The plugin: what a turn gets, and how a connection is checked |
| [`connection.rs`](src/connection.rs) | Credentials, site and the defaults of each bot |
| [`tools.rs`](src/tools.rs), [`schema.rs`](src/schema.rs) | The tools, and what each one takes and returns |
| [`client.rs`](src/client.rs), [`answers.rs`](src/answers.rs) | The requests to Datadog, and the parts of its answers that are used |
| [`summary.rs`](src/summary.rs), [`trace.rs`](src/trace.rs) | How an answer is cut down to what fits a model's context |
| [`moment.rs`](src/moment.rs) | Times such as `now-15m` |

The keys go only to the API of the chosen site. The client follows no redirects, because one would carry the keys to another host.

Tanuki refuses a query with unbalanced quotes or parentheses, so a search never leaves the bot’s default service by accident.
