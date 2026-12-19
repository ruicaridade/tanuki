# Workflows

Enable `workflows` to connect a trigger to agents, code or delivery steps. Use `workflow_capabilities` to discover the available triggers, filters and destinations.

## Creating workflows

- Use `notify_on_event` for a fixed message when an event matches, such as a [Sentry regression](../../integrations/sentry/README.md). Ordinary filters need no model at delivery. For a more complex rule, supply a `decision` with instructions and examples. An isolated agent decides whether to send the message.
- Use `schedule_message` with the [schedules plugin](../schedules/README.md) for a fixed message at a particular time or on a recurring schedule.
- Use `create_workflow` for a custom graph. See the [authoring guide](skills/build-workflows/SKILL.md) for step types and examples.

The message tools create ordinary editable workflows. Omit `plugin` and `target` for a private dashboard notification. Set both for external delivery. The tools save a draft by default. Set `activate=true` to request activation after verification.

## Simulation

Use **Simulate** in the editor, `simulate_workflow` or `POST /plugins/workflows/simulate` to test an unsaved graph. Supply hypothetical step results and blocked steps to trace branches. The API and tool can also check expected output IDs. Structural simulation runs no models or external actions. Behavioural verification can run the configured model in isolation.

## Workflow state

A workflow or scheduled turn can keep named checkpoints with `read_workflow_state` and `write_workflow_state`. Each entry belongs to one bot in one workflow and holds up to 16,000 characters. Write the last read revision, starting at zero. Reconcile a conflict using the current value and revision. Deleting the workflow clears its entries. Keep delivery receipts separate from pending attempts. These entries cannot make a remote write atomic.

## Runtime watchdog

For [scheduled work](../schedules/README.md), enable both `schedules` and `workflows`. Tanuki queues a deadline independently of the wake-up when a signed-in user creates a schedule. Each check arms the next occurrence for a recurring schedule. Startup also arms existing schedules. Manual runs get their own deadline and leave recurring checks unchanged.

Tanuki records a failure if the scheduled trigger is missing, a turn has not finished, or a workflow step remains unconfirmed 15 minutes after the expected time. For matched plugin events the deadline runs from the triggering event. Conversation workflows get a check when a turn is requested. Requests answered by steering and intentionally skipped branches count as complete. Blocked steps, failed turns and exhausted action hooks can start recovery immediately. The deadline and early signals share a key per occurrence.

## Verification and repair

Bot-authored graphs undergo structural simulation before saving. For conditional decisions directly on ordinary plugin events the bot must supply synthetic examples on the agent step. Each example has an input string and the expected exact response. Include one example for each accepted label and exercise both sides of each condition. There are up to six examples per step and eight per workflow. Downstream agents can also declare examples. Tool-dependent steps can supply data to such a decision.

Before activation, two isolated verifier turns derive cases from the saved request and the typed event catalogue. Neither sees the plan or the other turn’s answers. The second looks for edge cases. Tanuki checks that the cases agree on the source, timing and expected results for identical inputs.

Both verifiers must say whether the user requires literal wording, even if they chose different inputs. Quoted filter values alone do not prescribe message text. A missing answer or disagreement triggers another check within the retry and cost limits. An unresolved conflict leaves verification inconclusive.

Tanuki freezes both sets of cases for the incident and checks the proposed workflow against them and the original decision examples. The repair prompt can include a counterexample from the first set. A failed independent check provides only a generic failure message. Probes use synthetic tool results and have no workspace, shared history or live tools.

Plugins can declare read tool classes in `simulation_tools`. When the request names the plugin or a tool, verification can include its Pydantic input and result schemas. Integration schemas require a connection assignment. Sentry, Datadog and Google Drive expose read schemas. Tanuki checks synthetic JSON results against the declared result type without constructing or calling the tool. Unregistered tools can only supply untyped synthetic observations. These checks cannot confirm the real request, its arguments or live permissions.

Verifiers return structured cases. Conditional cases must show distinct outcomes and label a boundary. A single field filter must include a positive and a negative case consistent with its operator. Tanuki also generates nearby values, including changes in capitalization and extra leading or trailing characters. A numeric cutoff should have examples at the cutoff and its nearest actionable neighbour. The runtime cannot independently prove that a labelled boundary captures the user's intent.

### Verifier configuration

Use registered model IDs to select a primary verifier per bot model and one optional backup per primary verifier.

```python
WorkflowsPlugin(
    verifier_models={"provider:bot-model": "provider:verifier-model"},
    verifier_fallbacks={"provider:verifier-model": "provider:backup-model"},
)
```

Tanuki validates model IDs at startup. The default primary is the bot's model. There is no implicit backup. To keep the bot as primary, omit `verifier_models` and key `verifier_fallbacks` by the bot's model ID. Only configure models authorized to see the captured request, event catalogue and failed event fields. Verification calls use the original bot's limits. The runtime records model selection on `workflows.expectations.requested`. If the primary times out, fails or returns unusable cases, it gets one retry with validation feedback. A configured backup can then try within the incident budget. An explicit unclear decision stops verification. If verification remains inconclusive, Tanuki leaves the proposal inactive. A plan failing valid cases goes to repair with the same cases frozen.

### Repair and manual edits

Repairs of literal comparisons must include the verified source condition. A repaired trigger, isolated decision and single gated output can become a direct message after the decision passes its examples. The source filter, output gate, fixed message and original examples must agree. Tanuki projects the examples onto the direct plan and reruns structural and behavioural checks before activation. Tool-dependent steps and decisions whose examples cannot be checked against the filter stay in the graph.

The watchdog emits `workflows.failure.detected`. Automatic repair requires a delegated revision, a recorded goal and current access. Workflows created by a bot with a recorded request start in automatic mode. Dashboard workflows start in manual mode. System rules stay read-only.

The workflow editor preserves the original creator category and selected maintenance mode across edits. Update the goal when you change the intended behaviour. Only the user whose request is on file sees that goal. Another editor must supply a goal to take over automatic maintenance. Saving a live workflow in automatic mode starts fresh checks in the background against that goal. The workflow remains live during checks. A successful check emits `workflows.maintenance.checked`. Until that exact revision passes its maintenance check, every proposed correction needs approval. This protection survives interruption, an inconclusive result, exhausted attempts and the end of a cooldown. An ordinary successful run cannot release it. Switching to manual mode invalidates pending proposals and stops sampled audits and repairs. The watchdog still sends private failure notices.

The repair turn gets available evidence about the occurrence and prior attempts. It can patch the event type, condition list or timer instruction and edit individual steps by ID. Edits can change trigger text, agent instructions, inputs and input conditions. Omitted properties are preserved. Tanuki validates the reconstructed graph and applies the same scope checks as for a full proposal. The model can also propose a replacement trigger, filter, schedule, graph, message or step instruction, including a standalone scheduled turn. The original plan must fail a case and the candidate must pass the frozen cases and original examples. Tanuki validates the revision and checks access again when applying it. Review is required for changes that can expand scope, including tool-enabled instructions, new sources, wider filters, changed recipients or external delivery behaviour. Credentials and approval policy are outside the proposal.

For an undeclared decision label or an output mismatch against a known case, the watchdog captures the failed input. An exact match reuses the frozen expectation. For an unseen input a verifier receives the saved request and event fields without seeing the observed result or proposal. The current revision must reproduce the failure in isolation. A replacement must pass the failed input, earlier regressions, both sets of activation cases and the original step examples. A valid but wrong label on an unseen input can still go undetected. Tool-dependent cases, missing or redacted inputs and non-reproducible failures require review. Recovery leaves the active plan unchanged in these cases.

### Outage notifications

A provider or delivery outage leaves the workflow unchanged. The watchdog records each distinct failed run and tracks outages separately from repair turns. The same notice rules apply to failures in manual mode. A one-off timer or a timer with no run left before expiry sends a private notice immediately.

For recurring timers and event workflows the creator receives one private notice after three consecutive failed runs or 24 hours without confirmed recovery, whichever comes first. The first failure schedules a durable `workflows.outage.requested` check, so the deadline works even without another run. Recovery or replacement of that revision makes the old deadline harmless. After a notice, further failures stay quiet until a later run completes the affected steps. Skipping a failed branch does not close the outage.

Intermittent failures also trigger a notice on the third failure within a rolling 24 hours, even with successful runs in between. The count starts over after a notice. Each change emits `workflows.outage.updated`. These thresholds are independent of `repair_attempts`. Waiting costs no model calls and never retries an external action.

### Confirming recovery

`workflows.activation.completed` records activation and `workflows.run.completed` records operational completion. A changed plan gets `workflows.repair.applied`. Only a subsequent qualifying occurrence with positive matching evidence can produce `workflows.repair.verified`. After a live repair the confirming run must exercise the failed case and provide delivery receipts. Simulation keeps the whole failed input. Confirmation compares the values and types of the fields that determine the decision, including filter fields. When the verifier supplies no decision fields, Tanuki uses the fields from the independent cases and falls back to the full input when that evidence is insufficient. Silence alone cannot confirm a fix. A recurring failure may wait for the next occurrence. Missed actions remain in history and recovery never sends them late. Check the destination before manually retrying an uncertain write.

`WorkflowsPlugin` defaults to three repair turns, an estimated one dollar per incident and a one-hour cooldown after exhaustion. After that same interval a new failure following an applied or deferred repair starts with fresh attempts, history and cost. Configure these with `repair_attempts`, `repair_budget` and `repair_cooldown`. The dollar guard checks priced usage before each additional request. A last call can cross the threshold. A repair or probe turn has a 15-minute deadline. The creator gets a private notice when approval is required, verification is inconclusive, or the budget or attempt limit is reached. Automatic retries stay quiet. If verification of a live failure is inconclusive, that revision receives one notice. The watchdog still records each failure in Health but suspends repeated verification and sampling until a later run demonstrates recovery or a new revision replaces it. Warnings cannot start workflows.

## Sampled audits

The watchdog records each completed check as `workflows.run.inspected`. The watchdog checks frozen cases directly for delivery count and required literal text. A completed decision outside those cases can trigger `workflows.audit.requested`. The verifier derives the expected delivery from the saved request, source fields and accepted examples without seeing the actual decision or plan. When wording is open, a text difference with the correct number of deliveries can trigger a separate isolated check of the delivered content. The judge sees the request, expected meaning and actual messages. Wrong facts, a reversed condition or a missing detail fail that check. Uncertainty leaves the result inconclusive. Activation and repair simulations use the same content check. Internal decision labels and explicitly requested text still require exact matches. It uses the configured verifier for the bot, which defaults to a fresh isolated call to the same model. A match, mismatch, inconclusive answer or stale review is recorded as `workflows.audit.completed`. Only a mismatch on a current revision starts failure handling. Recovery must reproduce it on the original plan, preserve the other frozen cases and verify the replacement. Missed writes are never replayed.

Sampling covers delegated event graphs with isolated decisions, complete inputs and confirmed receipts for any outputs. It skips timers, code steps, tool-dependent cases, redacted inputs, pending approvals and active repairs. The check cannot find an event that never arrived or a silent miss on an unsampled input. A verifier can also be wrong.

`WorkflowsPlugin` samples 5% of eligible runs by default. Silent runs and runs within 24 hours of an applied or confirmed repair each add another 5 percentage points. The draw is stable for a given occurrence. Configure the base probability with `audit_rate` from zero to one. Set it to zero to disable paid audits. With audits enabled, unfamiliar wording on a known case can go directly to the content check. Each verifier turn counts against the daily allowance, including a second turn to judge wording.

Each bot has a separate rolling 24-hour audit allowance. Defaults are `audit_daily_limit=10` single-request turns and `audit_daily_budget=Decimal("0.25")` in estimated US dollars. Either limit can be set to zero. The cost threshold checks settled usage before starting a turn, so the last call can cross it. An outstanding or unpriced audit blocks further samples for that bot until priced or outside the window. Ordinary bot limits still apply. Any subsequent repair uses the normal incident budget.

## Workflow health

Open **Workflows → Health** or request `GET /plugins/workflows/health?days=7`. Choose 7 or 30 days. Only your own activity on workflows you can currently edit appears. The report groups revisions together and links to the current plan. It counts distinct checked occurrences, detected failures, private watchdog notices, repair attempts, applied changes, approvals and live confirmations. A sampled failure and its completed check count as one run. Live confirmations refer to the same revisions applied during the selected period. The cost breakdown uses recorded model turns for initial verification, recovery and sampling. It excludes ordinary execution and flags turns with missing prices. Historical successful runs before inspection events were introduced cannot be counted.

## Audit trail

The creator with edit access can inspect `GET /plugins/workflows/{workflow_id}/recovery` for the status, missed occurrences, pending proposal, attempts, estimated cost and event trail. Use `POST /plugins/workflows/{workflow_id}/recovery/{approval_id}/approve` to approve the current proposal once. `GET /plugins/workflows/{workflow_id}/revisions` returns saved plans. The bot can use `read_workflow_repairs` on later authorized turns within the original memory visibility rules. Count `workflows.repair.requested` separately from probe turns.

A deadline warning does not cancel a late run. Long runs and pending approvals can exceed the grace period. Checks resume after downtime and skip intervening overdue intervals. An outage of Tanuki itself needs an independent uptime check. Detecting a provider that stops sending events needs a heartbeat or reconciliation against the provider.

## Bot controls

These controls apply to all bot turns, including scheduled work and workflow steps.

Bot owners can read or replace a policy with `GET` or `PUT /bots/{name}/controls`. Omitted values reset to defaults on replacement. An example policy is shown below.

```json
{
  "paused": false,
  "hourly_requests": 50,
  "daily_requests": 300,
  "hourly_usd": "1.50",
  "daily_usd": "10",
  "approval_tools": ["schedule_message"]
}
```

Limits count model calls since policy creation over rolling windows. A request reserves a slot before it starts. Each outstanding call reserves estimated spend using the model price, input size and output allowance. Without a price the estimate is $0.10. Known charges replace estimates and confirmed rejections release the reserved dollars. Uncertain charges retain their estimate through the rolling window. Estimates can differ from actual billing. Interactive turns have queue priority over scheduled and workflow turns.

Pausing stops work at the next check before a turn, model request, tool, workflow step or bot-owned external write. An in-flight operation can finish. Pausing rejects pending approvals. Resuming leaves recurring schedules in place and does not replay skipped work.

List pending tool calls with `GET /bots/{name}/approvals`. Review the exact arguments and send `{"approved":true}` or `{"approved":false}` to `PUT /bots/{name}/approvals/{approval_id}`. Decisions expire after 24 hours. The gate applies to named model tools. For fixed deliveries, gate `schedule_message`, `notify_on_event`, `create_workflow` and `activate_workflow`. Already active workflows do not call those tools at delivery time.
