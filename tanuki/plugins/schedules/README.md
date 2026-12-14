# Scheduled workflows

Ask a bot you can edit to run a recurring task. Give it a time zone, the work to do and a destination it can reach with its tools. For example, “Every day at 8 AM London time, find the five most important AI and startup stories from the past day. Post one line and a link per story to #morning-brief.”

The bot runs with its own model, tools and connections. It gets a private conversation per schedule and no automatic reply destination. The creator must still have edit access when the bot wakes.

## API

Send an authenticated `POST /plugins/schedules/bots/{name}` with a five-field cron expression. The time zone defaults to UTC. An optional `expires_at` accepts an ISO 8601 timestamp with an offset.

```json
{
  "cron": "0 8 * * *",
  "timezone": "Europe/London",
  "instruction": "Find the five most important AI and startup stories from the past day. Post one line and a link per story to #morning-brief."
}
```

The response includes the `subscription_id` and the next expected run in UTC (`next_run`). A subscription hook registers the cron with DBOS after the creation transaction commits. Allow a few seconds for registration.

- `POST /plugins/schedules/bots/{name}/{subscription_id}/runs` queues an extra run and returns its event ID. The next scheduled time stays the same.
- `GET /bots/{name}/subscriptions` lists schedules under `schedules.trigger.fired`.
- `DELETE /bots/{name}/subscriptions/{subscription_id}` cancels future runs. A turn already in progress can finish.

## Timing

The clock follows local time. A time skipped when clocks advance runs at the first valid minute. A repeated time runs only once.

DBOS owns one recurring cron per active subscription. Each occurrence emits a `schedule.fired` event. A failed run leaves the next occurrence intact. Turns for the same schedule run in order. Separate schedules can run at the same time.

Tanuki reconciles registrations on startup and when subscriptions or bots are removed. DBOS resumes queued work after a restart. Automatic backfill is off, so occurrences missed during downtime can be skipped. Use the runs endpoint for a catch-up run.
