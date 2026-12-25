---
name: tanuki-workflows
description: Design or debug event-driven and scheduled Tanuki workflows, including subscription matching, bot turns, delivery and recovery after interruptions.
---

# Trace a workflow

Pick one occurrence and its intended result. For an incident, start at the first event and follow `causation_id`. The [plugin guide](../../../plugins/README.md#following-a-request) lists what Core records. Approvals, repairs and dashboard edits start their own correlation ID, so causation is the reliable link. For a design, identify the code that would produce each event.

## Find the trigger

- **Schedule.** Trace registration through `crates/core/src/engine/scheduler.rs` and firing through `crates/core/src/engine/execution.rs`. For a saved bot schedule, follow the `fire` hook in `plugins/automation/schedules/src/lib.rs` to the event it emits.
- **Conversation.** Start at `crates/core/src/hooks/subscriptions.rs`. Follow the matcher in `crates/core/src/services/subscription_matcher.rs` and the access checks in `crates/core/src/hooks/turns.rs` and `crates/core/src/services/turn_runner.rs`.
- **Graph.** Check that the deployment enables `workflows`. Trace event triggers from `triggers.rs` through `listener.rs` into `WorkflowExecution::start` in `plugins/automation/workflows/src`. Compare the saved graph with `WorkflowExecution::advance` and `StepResults::collect`. Use `plugins/automation/workflows/tests/outputs.rs` for an example without the dashboard.
- **Checks and repairs.** Check that the deployment enables `maintenance`. Follow `safeguard.rs` in Workflows to the `WorkflowReviewRequested` hook for activation. The `#[hooks]` block in `plugins/automation/maintenance/src/lib.rs` lists every other entry point, for missed or failed runs and for corrections.
- **Code.** Follow `code.rs` in Workflows to `workflow_workspace` of the plugin with the role `Sandbox`, which is `plugins/infrastructure/computers` in a default build. Check the selected runner and compare the saved policy with the provider's current policy.

## Follow delivery

Trace `EventStore` in `crates/core/src/engine/store.rs` through matching and enqueueing. Resolve the hook in `crates/core/src/engine/registry.rs` and follow it through execution. For a bot turn, continue to each `bot.message.requested`, which `send_message` emits while the turn runs, and to its delivery hook in `crates/tanuki/src/plugin/replies.rs` or `channels.rs`. Then find the completion event. For an incident, report the last confirmed effect and the first missing one with their event or hook identifiers.

## Check recovery

For each external write, identify what survives a crash on either side of provider acceptance. Compare hook reservations in `crates/core/src/engine/execution.rs` with `crates/core/tests/events.rs`, or turn checkpoints in `crates/tanuki/src/checkpoints.rs` with `crates/core/tests/recovery.rs`. Identify where duplicates are suppressed and where repeat delivery remains possible.

Use `crates/core/src/routers/events.rs` and `crates/core/src/services/failed_hooks.rs` to distinguish retry from resolution. For an uncertain write, reconcile the operation ID with the provider before deciding whether any work remains.
