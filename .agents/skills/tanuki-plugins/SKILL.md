---
name: tanuki-plugins
description: Use when writing or extending a Tanuki plugin, adding an integration or model provider, or exposing a new tool to bots.
---

# Build a plugin

## Choose the extension point

Identify who initiates the action, whose credentials it uses and who consumes the result. Look for an existing plugin that owns that relationship.

Read the relevant roles in `tanuki/lib/plugin.py`. Search each candidate role for an implementation and a consumer. For example, `rg -n -w WorkflowDestination tanuki` shows both where a destination is offered and how a workflow uses it. Choose the smallest combination that covers the behaviour.

## Follow one working path

Trace a comparable plugin from `Tanuki.register` in `tanuki/app.py` through its dependencies to one observable result. Follow each applicable role.

- **Connected service.** Trace a connection through `tanuki/services/connection.py` and `PluginRegistry.open_turn`. Decide which settings belong to the connection and which narrow access for an individual bot.
- **Tool.** Compare a sibling tool's declaration with how `tanuki/tools/toolbox.py` runs it. Decide whether the model needs a result in this turn or a later event can deliver it.
- **Provider.** Find where the consumer selects a provider. Check when resources open and who closes them on failure.
- **Incoming event.** Follow `tanuki/routers/events.py` into a similar source. Identify where it verifies the sender, parses the payload and identifies repeat deliveries.

For a new plugin, register its instance in the consuming application when in scope. Otherwise, report the registration the consumer needs. Verify where the new capability appears when enabled and what happens when its plugin or required access is absent.
