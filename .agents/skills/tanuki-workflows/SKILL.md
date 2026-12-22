---
name: tanuki-workflows
description: Design or debug event-driven and scheduled Tanuki workflows, including subscription matching, bot turns, delivery and recovery after interruptions.
---

# Trace a workflow

Pick one occurrence and its intended result. For an incident, start at the first event and follow `causation_id`. The [plugin guide](../../../packages/core/tanuki/plugins/README.md#following-a-request) lists what Core records. Approvals, repairs and dashboard edits start their own correlation ID, so causation is the reliable link. For a design, identify the code that would produce each event.

## Find the trigger

- **Schedule.** Trace registration through `packages/core/tanuki/lib/engine/schedules.py` and firing through `packages/core/tanuki/lib/engine/execution.py`. For a saved bot schedule, follow `SchedulesPlugin.fire` to the event it emits.
- **Conversation.** Start at `SubscriptionHooks.match` in `packages/core/tanuki/hooks/subscriptions.py`. Follow the matcher and the access checks in `packages/core/tanuki/hooks/turns.py`.
- **Graph.** Check where the app registers `WorkflowsPlugin`. Trace event triggers from `triggers.candidates` through `TriggerListener` into `execution.start_event` in `packages/core/tanuki/plugins/automation/workflows`. Compare the saved graph with `execution.advance` and `results.dependencies`. Use `packages/core/tests/test_workflow_outputs.py` for an example without the dashboard.
- **Checks and repairs.** Check where the app registers `MaintenancePlugin`. Follow `WorkflowSafeguard.request_review` to the `WorkflowReviewRequested` hook for activation. `MaintenanceHooks` lists every other entry point, with `Watchdog` for missed or failed runs and `Repairs` for corrections, in `packages/core/tanuki/plugins/automation/maintenance`.
- **Code.** Follow the injected executor from `get_workflow_code` to the configured sandbox's `workflow_workspace`. Check the selected runner and compare the saved policy with the provider's current policy.

## Follow delivery

Trace `EventStore.append` in `packages/core/tanuki/lib/engine/events.py` through matching and enqueueing. Resolve the hook in `packages/core/tanuki/lib/engine/hooks.py` and follow it through execution. For a bot turn, continue to its completion event and delivery handler. For an incident, report the last confirmed effect and the first missing one with their event or hook identifiers.

## Check recovery

For each external write, identify what survives a crash on either side of provider acceptance. Compare hook reservations in `packages/core/tanuki/lib/engine/execution.py` with `packages/core/tests/test_events.py`, or turn checkpoints in `packages/core/tanuki/lib/engine/checkpoints.py` with `packages/core/tests/test_recovery.py`. Identify where duplicates are suppressed and where repeat delivery remains possible.

Use `packages/core/tanuki/routers/events.py` and `packages/core/tanuki/services/failed_hooks.py` to distinguish retry from resolution. For an uncertain write, reconcile the operation ID with the provider before deciding whether any work remains.
