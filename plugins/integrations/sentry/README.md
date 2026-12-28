# Sentry

Turn Sentry on in the dashboard, or list `sentry` in `TANUKI_PLUGINS`. It runs as [a program of its own](../../README.md#a-plugin-as-its-own-program). Create a connection with the organization, the server address and an internal integration's token, then assign it to a bot. [`plugin.json`](plugin.json) lists the tools, the events and the settings of a connection and a bot.

A connection is read-only until an admin turns that off. A bot limited to some projects can't read or change issues of others: Tanuki looks up the issue's project before each change. The token goes only to the connection's address, and the client follows no redirects.

| File | Holds |
| --- | --- |
| [`lib.rs`](src/lib.rs) | The plugin: what a turn gets, how a connection is checked and how a webhook is answered |
| [`connection.rs`](src/connection.rs) | Credentials, address, projects and the webhook's settings |
| [`tools.rs`](src/tools.rs), [`schema.rs`](src/schema.rs) | The tools, and what each one takes and returns |
| [`issues.rs`](src/issues.rs) | Which issues and projects a bot may see and change |
| [`client.rs`](src/client.rs), [`wire.rs`](src/wire.rs) | The requests to Sentry, and the parts of its answers that are used |
| [`details.rs`](src/details.rs) | How an event is cut down to what fits a model's context |
| [`webhook.rs`](src/webhook.rs), [`subscription.rs`](src/subscription.rs) | Regressions that Sentry reports, and which triggers a bot may have |

## Regression alerts

The normal connection is enough to search issues and inspect their current `substatus`. To react when an issue regresses, enable `sentry` and `workflows` and configure an incoming integration. Use a dedicated installation for one organization. Connect each bot to that organization and restrict its project list as appropriate.

Point the integration's webhook at `POST /events/sentry`. Supply `TANUKI_SENTRY_WEBHOOK` as a JSON object through your secret store. Set `organization` to the slug, `base_url` to the same server address as the connection (default `https://sentry.io`), `installation_id` to the installation UUID and `client_secret` to the integration client secret. Keep the connection's API token separate. Restart Tanuki after changing the setting. Only connections with the same server address and organization receive the alerts. Every server address must use HTTPS. The endpoint checks the [Sentry signature](https://docs.sentry.io/integrations/integration-platform/webhooks/) against the original request body and checks the installation ID.

Choose one source for the deployment.

- For [issue webhooks](https://docs.sentry.io/integrations/integration-platform/webhooks/issues/), subscribe to issues and omit `regression_rule`. Tanuki accepts an `unresolved` action with status `unresolved` and substatus `regressed`. It uses the issue ID and normalized `lastSeen` timestamp to collapse identical deliveries. This timestamp can change on a later occurrence.
- For [issue alerts](https://docs.sentry.io/integrations/integration-platform/webhooks/issue-alerts/), create a rule that fires **only when a resolved issue regresses**. Give it a unique label, configure the integration as a notification action and set `regression_rule` to that exact label. Tanuki relies on the rule for the regression condition, reads the environment from the triggering event or its tags and deduplicates by issue and event ID. Check the provider's alert frequency settings.

For production-only monitoring, verify a sample delivery contains the environment. The issue payload can omit it. Prefer the dedicated alert rule with environment tags in that case. Unknown environments never match an equality filter for production. A quiet webhook cannot establish that the integration is healthy.

Use the `sentry.issue.regressed` trigger. Filter on `project`, `environment`, `organization` or `issue_id`. For a fixed notification, use `notify_on_event`. Put `{event}` in the text for the project and issue number or provide a literal message. Graph simulation checks routing after a matching trigger. Verify the integration separately with a controlled regression and a negative example before relying on it.
