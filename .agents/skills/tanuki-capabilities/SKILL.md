---
name: tanuki-capabilities
description: Discover supported Tanuki capabilities or diagnose a bot's missing tool, skill or trigger.
---

# Discover capabilities

Start with the action, the actor and the target deployment. Trace one concrete example through the relevant layers.

- **Implemented.** Search for the action in `crates/features`, `plugins`, `crates/core/src/tools` and the harness tools in `crates/worker/src`. Check the input schema and implementation for the operation's limits.
- **Registered.** Find the deployment's binary. Check that it links the plugin. `crates/server` links everything in `crates/features`. Others come through a Cargo feature of `crates/server`, its own `main` or a [folder with plugins](../../../examples/folder/README.md#plugins-and-model-providers), and that `TANUKI_PLUGINS`, `TANUKI_MORE_PLUGINS`, `Tanuki::plugin` or the dashboard's **Settings → General** enables it. Check the settings the plugin reads in `load` and `start`.
- **Available to this bot.** Follow `crates/core/src/tools/turn.rs` into the plugin's `turn` or `integrate`. Check what the assigned connection contributes. Trace skill precedence through `BotTurnService::take_turn` in `crates/core/src/services/bot_turn.rs`, and compare the built-in tools with the bot's configuration.
- **Allowed for this request.** Follow binding and invocation in `crates/core/src/mcp/toolbox.rs` and the bot's grants in `crates/core/src/policy/governance.rs`. Check the participants' access and what the provider account can do on the target resource.
- **Visible in the dashboard.** Trace the control back to the response that populates it. For workflow triggers, actions and runners, follow the capabilities service in `crates/features/workflows` into the registered providers and check the current user's access.

Cite the deciding code or configuration. If only the checkout is available, name the deployment facts still needed. Recommend a change only for a confirmed gap.
