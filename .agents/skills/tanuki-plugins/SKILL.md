---
name: tanuki-plugins
description: Use when writing or extending a Tanuki plugin, adding an integration or model provider, or exposing a new tool to bots.
---

# Build a plugin

## Choose the extension point

Identify who initiates the action, whose credentials it uses and who consumes the result. Look for an existing plugin that owns that relationship.

Read the relevant roles in `packages/core/tanuki/plugin`. A plugin outside this repository imports only from `tanuki.plugin`. Search each candidate role for an implementation and a consumer. For example, `rg -n -w WorkflowAction packages/core/tanuki` shows both where an action is offered and how a workflow uses it. Choose the smallest combination that covers the behaviour.

## Follow one working path

Trace a comparable plugin from `Tanuki.register` in `packages/core/tanuki/app.py` through its dependencies to one observable result. Follow each applicable role.

- **Connected service.** Trace a connection through `packages/core/tanuki/services/connection.py` and `PluginRegistry.open_turn`. Decide which settings belong to the connection and which narrow access for an individual bot.
- **Tool.** Compare a sibling tool's declaration with how `packages/core/tanuki/tools/toolbox.py` runs it. Decide whether the model needs a result in this turn or a later event can deliver it.
- **Provider.** Find where the consumer selects a provider. Check when resources open and who closes them on failure.
- **Incoming event.** Follow `packages/core/tanuki/routers/events.py` into a similar source. Identify where it verifies the sender, parses the payload and identifies repeat deliveries.
- **Skills.** Follow `Plugin.skill_directories` through `load_global_skills` and `PluginRegistry.open_turn`. Compare Workflows with Google Drive to choose which bots should see each directory. For skills loaded from storage, trace `SkillProvider` on Skill Packages. Check that the bot’s Skills tab agrees with its next turn with and without a connection.
- **Dashboard.** Trace `dashboard_assets` on Memory through `packages/core/tanuki/plugins/interfaces/dashboard/assets.py` and `web/src/extensions/registry.ts`. For a separate distribution, use the [SDK](../../../packages/core/tanuki/plugins/interfaces/dashboard/web/sdk/README.md). Trace the feature's API with the dashboard disabled, then check the UI with the feature enabled and disabled. Keep authorization on the owning API.

For a new plugin, follow the `tanuki.plugins` entry points in `packages/core/pyproject.toml` and the loader in `packages/core/tanuki/plugin/discovery.py`. Export a zero-argument class or factory under its plugin name. Enable it explicitly in the consuming application when in scope, or use `Tanuki.register` for a configured instance. Otherwise, report the registration the consumer needs. Verify where the new capability appears when enabled and what happens when its plugin or required access is absent.
