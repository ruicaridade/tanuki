# Workflows

Enable `workflows` to connect a trigger to agents, code or delivery steps. Use `workflow_capabilities` to discover the available triggers, filters and destinations.

## Creating workflows

- Use `notify_on_event` for a fixed message when an event matches, such as a [Sentry regression](../../../plugins/integrations/sentry/README.md). Ordinary filters need no model at delivery. For a more complex rule, supply a `decision` with instructions and examples. An isolated agent decides whether to send the message.
- Use `schedule_message` with the [schedules plugin](../schedules/README.md) for a fixed message at a particular time or on a recurring schedule.
- Use `create_workflow` for a custom graph. See the [authoring guide](skills/build-workflows/SKILL.md) for step types and examples.

The message tools create ordinary editable workflows. Omit `plugin` and `target` for a private dashboard notification. Set both for external delivery. The tools save a draft by default. Set `activate=true` to request activation after verification.

## Simulation

Use **Simulate** in the editor, `simulate_workflow` or `POST /plugins/workflows/simulate` to test an unsaved graph. Supply hypothetical step results and blocked steps to trace branches. The API and tool can also check expected output IDs. Structural simulation runs no models or external actions. Behavioural verification can run the configured model in isolation.

## Workflow state

A workflow or scheduled turn can keep named checkpoints with `read_workflow_state` and `write_workflow_state`. Each entry belongs to one bot in one workflow and holds up to 16,000 characters. Write the last read revision, starting at zero. Reconcile a conflict using the current value and revision. Deleting the workflow clears its entries. Keep delivery receipts separate from pending attempts. These entries cannot make a remote write atomic.

## Verification and repair

Add the [maintenance plugin](../maintenance/README.md) to verify bot-authored workflows before activation, detect missed or failed runs, repair workflows and report their health. Without it, `activate=true` makes a workflow live immediately after structural simulation. A workflow with a code step that a bot wrote never goes live on the bot's word. With the maintenance plugin it waits for the person who asked to approve it in the editor. Without it Tanuki refuses, and an admin activates the saved draft in the dashboard. `GET /plugins/workflows/{workflow_id}/revisions` returns saved plans either way.

## Bot controls

These controls apply to all bot turns, including scheduled work and workflow steps.

Bot owners can read or replace a policy with `GET` or `PUT /bots/{name}/controls`. Omitted values reset to defaults on replacement. An example policy is shown below.

```json
{
  "paused": false,
  "hourly_requests": 50,
  "daily_requests": 300,
  "approval_tools": ["schedule_message"]
}
```

Limits count model calls and their estimated cost since policy creation over rolling windows. A request reserves a slot before it starts and adds its cost when it finishes, so the request that crosses `hourly_usd` or `daily_usd` still completes and the next one is refused. Limits need a worker that runs Tanuki's own agent loop and dollar limits need a [known price](../../worker/README.md#prices). Otherwise the bot refuses to work while the limit is set and says why. Interactive turns have queue priority over scheduled and workflow turns.

Pausing stops work at the next check before a turn, model request, tool, workflow step or bot-owned external write. An in-flight operation can finish. Pausing rejects pending approvals. Resuming leaves recurring schedules in place and does not replay skipped work.

List pending tool calls with `GET /bots/{name}/approvals`. Review the exact arguments and send `{"approved":true}` or `{"approved":false}` to `PUT /bots/{name}/approvals/{approval_id}`. A request expires after an hour. Arguments longer than 10,000 characters are cut and say so. Only an owner decides on tools in `approval_tools`. Some tools instead ask [the people in the conversation to confirm](../../../plugins/README.md#confirming-a-tool). The gate applies to named model tools. For fixed deliveries, gate `schedule_message`, `notify_on_event`, `create_workflow` and `activate_workflow`. Already active workflows do not call those tools at delivery time.

## Reporting failures

A workflow remembers the conversation it was created in. A failed run, a blocked step, a tool waiting for approval and each watchdog warning are [reported there](../../../plugins/README.md#telling-people-about-failures). Failures are reported at most once a day, with the reason the step stopped. A workflow created in the dashboard reports only to the dashboard. Editing a workflow or a draft anywhere keeps the conversation it reports to.
