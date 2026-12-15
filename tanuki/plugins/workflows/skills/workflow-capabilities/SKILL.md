---
name: workflow-capabilities
description: Use when asked what you can automate, which integrations you can use, or why a workflow cannot run.
---

Call workflow_capabilities for the current user and bot. Check each requested trigger, action and runner against that result. Check your available tools for work that can happen inside an agent turn.

Match the exact event and its filter fields. Use the integration's skill for provider-specific choices. A trigger starts a new run. If the request needs a later event, check whether a separate workflow can correlate it to the original item.

Check required connections against connected_plugins. For plugin outputs use the primary bot's connection and the destination hint. Only chain after a delivery that returns a result. Confirm write access through the provider's validation before promising delivery.

Use code only with a listed runner and its current workflow_code policy. Keep credentials out of instructions and code.

For feasibility questions, report what can work now and the smallest missing prerequisite. Leave workflows unchanged.
