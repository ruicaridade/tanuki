# Datadog

List `datadog` in `TANUKI_PLUGINS`. Create a connection with the organization’s site, API key and a read-only application key. Assign it to the bot.

The bot can query logs, metrics, traces, monitors and Error Tracking. A bot’s default service narrows searches unless it names a different service. Use the application key’s permissions to control access. See [connection and bot settings](src/connection.rs).

| File | Holds |
| --- | --- |
| [`lib.rs`](src/lib.rs) | The plugin: what an admin connects and what a turn gets |
| [`connection.rs`](src/connection.rs) | Credentials, site and the defaults of each bot |
| [`tools.rs`](src/tools.rs), [`schema.rs`](src/schema.rs) | The tools, and what each one takes and returns |
| [`client.rs`](src/client.rs), [`answers.rs`](src/answers.rs) | The requests to Datadog, and the parts of its answers that are used |
| [`summary.rs`](src/summary.rs), [`trace.rs`](src/trace.rs) | How an answer is cut down to what fits a model's context |
| [`moment.rs`](src/moment.rs) | Times such as `now-15m` |

Pass `Datadog::new(builder)?` to `Tanuki::plugin` to use your own HTTP client, such as one with a proxy. It takes a `reqwest::ClientBuilder` and always turns redirects off, because a redirect would carry the keys to another host.

Tanuki refuses a query with unbalanced quotes or parentheses, so a search never leaves the bot’s default service by accident.
