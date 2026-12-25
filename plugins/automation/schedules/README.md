# Scheduled workflows

A schedule emits `schedules.trigger.fired` once or repeatedly. With the workflows plugin, a trigger can send a fixed message, run code on a configured runner or start an agent. A workflow includes its own timer. Avoid creating a second schedule.

## Fixed messages

For example, ask a bot to post “Standup in 10 minutes” to a Slack channel every weekday at 09:00 Europe/London. The `schedule_message` tool builds a trigger with fixed text connected directly to an output. Use `plugin` and `target` for an integration, or omit both for a dashboard notification. The tool saves a draft unless `activate` is true. External delivery requires owner access and a valid connection. At firing time the workflow checks current access and sends the text without a model request.

## Scheduled turns

Ask a bot you can edit to run a task that needs judgment. Give it a time zone, the work to do and a destination it can reach with its tools. For example, “Every day at 8 AM London time, find the five most important AI and startup stories from the past day. Post one line and a link per story to #morning-brief.”

The bot runs with its own model, tools and connections. It gets a private conversation per schedule and answers nobody, so to tell someone it needs a channel. Name it in the instruction, with an address from the bot's `list_channels`, and grant the bot the permission to write there. The creator must still have edit access when the bot wakes.

## API

Send an authenticated `POST /plugins/schedules/bots/{name}` with an instruction and either a future `run_at` timestamp with an offset or a five-field `cron` expression. The time zone defaults to UTC. An optional `expires_at` accepts an ISO 8601 timestamp with an offset.

```json
{
  "cron": "0 8 * * *",
  "timezone": "Europe/London",
  "instruction": "Find the five most important AI and startup stories from the past day. Post one line and a link per story to #morning-brief."
}
```

For a one-time inspection, supply a future date.

```json
{
  "run_at": "2030-12-18T15:30:00Z",
  "instruction": "Check Sentry API-42 once. Post to Slack C12345 only if it recurred after the deploy."
}
```

The response includes the `subscription_id` and the next expected run in UTC (`next_run`). A subscription hook queues a delayed wake-up or registers a cron with DBOS after the creation transaction commits. A one-off wake-up checks the subscription and expiry again before emitting the trigger. It can run late after a restart. Its subscription remains available for inspection and manual runs. Allow a few seconds for registration.

- `POST /plugins/schedules/bots/{name}/{subscription_id}/runs` queues an extra run and returns its event ID. The next scheduled time stays the same.
- `GET /bots/{name}/subscriptions` lists schedules under `schedules.trigger.fired`.
- `DELETE /bots/{name}/subscriptions/{subscription_id}` cancels future runs. A turn already in progress can finish.

## Timing

Recurring schedules follow local time. A time skipped when clocks advance runs at the first valid minute. A repeated time runs only once. An expression that restricts both the day of the month and the weekday runs when either matches, so `0 8 1 * mon` runs on the first of the month and on every Monday.

DBOS owns the recurring cron of each active subscription, split in two when it restricts both the day of the month and the weekday. Each occurrence emits a `schedule.fired` event. A failed run leaves the next occurrence intact. Turns for the same schedule run in order. Separate schedules can run at the same time.

Tanuki reconciles registrations on startup and when subscriptions or bots are removed. DBOS resumes queued work after a restart. Automatic backfill is off, so occurrences missed during downtime can be skipped. Use the runs endpoint for a catch-up run.

## Runtime watchdog

Enable [maintenance](../maintenance/README.md#runtime-watchdog) to verify bot-created schedules and detect missed triggers and stalled runs.
