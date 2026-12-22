---
name: tanuki-plugins
description: Use when writing or extending a Tanuki plugin, adding an integration or model provider, or exposing a new tool to bots.
---

# Build a plugin

## Choose the extension point

Identify who initiates the action, whose credentials it uses and who consumes the result. Look for an existing plugin that owns that relationship.

Read the relevant roles in `packages/core/tanuki/plugin`. A plugin outside this repository imports only from `tanuki.plugin`. Search each candidate role for an implementation and a consumer. For example, `rg -n -w WorkflowAction packages/core/tanuki` shows both where an action is offered and how a workflow uses it. Choose the smallest combination that covers the behaviour.

## Follow one working path

Start from the closest example. Copy Memory for tools and storage, Datadog for a connected service and [`scripts/chat_plugin.py`](scripts/chat_plugin.py) for a chat service. Each uses only the public API. Read the matching section of the [plugin guide](../../../packages/core/tanuki/plugins/README.md) before the code.

Trace a comparable plugin from `Tanuki.register` in `packages/core/tanuki/app.py` through its dependencies to one observable result. Follow each applicable role.

- **Connected service.** Trace a connection through `packages/core/tanuki/services/connection.py` and `PluginRegistry.open_turn`. Decide which settings belong to the connection and which narrow access for an individual bot.
- **Tool.** Compare a sibling tool's declaration with how `packages/core/tanuki/tools/toolbox.py` runs it. Decide whether the model needs a result in this turn or a later event can deliver it.
- **Provider.** Find where the consumer selects a provider. Check when resources open and who closes them on failure.
- **Chat service.** Combine `EventSource`, `TurnSource`, `Observer` and `ReplyChannel`. Settle credentials, accounts and public addresses with the guide's section on receiving messages. Core writes the failure messages, so post them unchanged.
- **Incoming event.** Follow `packages/core/tanuki/routers/events.py` into a similar source. Identify where it verifies the sender, parses the payload and identifies repeat deliveries.
- **Skills.** Follow `Plugin.skill_directories` through `load_global_skills` and `PluginRegistry.open_turn`. Compare Workflows with Google Drive to choose which bots should see each directory. For skills loaded from storage, trace `SkillProvider` on Skill Packages. Check that the bot’s Skills tab agrees with its next turn with and without a connection.
- **Dashboard.** Trace `dashboard_assets` on Memory through `packages/core/tanuki/plugins/interfaces/dashboard/assets.py` and `web/src/extensions/registry.ts`. For a separate distribution, use the [SDK](../../../packages/core/tanuki/plugins/interfaces/dashboard/web/sdk/README.md). Trace the feature's API with the dashboard disabled, then check the UI with the feature enabled and disabled. Keep authorization on the owning API.

A plugin outside this repository is passed to `Tanuki.register`. A bundled one also needs a zero-argument class or factory under its name in the `tanuki.plugins` entry points of `packages/core/pyproject.toml`, followed by `uv sync --all-packages --all-extras`. Enable it explicitly in the consuming application when in scope. Otherwise, report the registration the consumer needs. Verify where the new capability appears when enabled and what happens when its plugin or required access is absent.

## Run it

Rehearse the plugin before finishing. [`scripts/rehearsal.py`](scripts/rehearsal.py) starts Core in one process with a scripted model, shortened retries and a signed-in admin. Point `TANUKI_DATABASE_URL` at a new, empty database for each run, run `uv run tanuki-migrate`, then:

```sh
uv run python .agents/skills/tanuki-plugins/scripts/chat_plugin.py
```

It prints the events that happened and what each room received. Write a similar script for your plugin outside the repository, with the service replaced by `httpx2.MockTransport`. Cover the normal case, a repeated delivery, a forged request, a person without access, a failing model and a service that is down.

A generated migration needs its comments removed and `make format`. `make check` needs Helm and Docker. Without Docker, set `TANUKI_CHECK_DATABASE_URL` to a disposable PostgreSQL database.
