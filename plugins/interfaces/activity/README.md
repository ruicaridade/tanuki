# Activity

Add `activity` to `TANUKI_PLUGINS` to inspect bot turns, events and estimated model usage. For a single bot, pass its UUID as `bot_id` to any of these endpoints.

- `GET /plugins/activity/usage` covers the last seven days by default. Set `days` to change the window.
- `GET /plugins/activity/turns` lists turns and their results.
- `GET /plugins/activity/events` lists events. Both lists accept `before` for pagination.

People who can only use a bot see the turns of its public conversations. When a conversation becomes private, its earlier turns and their usage disappear for them too.

Use [outcomes](../../automation/outcomes/README.md) to track what happened after a turn, or [bot controls](../../automation/workflows/README.md#bot-controls) to limit spending.
