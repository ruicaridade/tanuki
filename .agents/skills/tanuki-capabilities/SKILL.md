---
name: tanuki-capabilities
description: Discover supported Tanuki capabilities or diagnose a bot's missing tool, skill or trigger.
---

# Discover capabilities

Start with the action, the actor and the target deployment. Trace one concrete example through the relevant layers.

- **Implemented.** Search for the action in `packages/core/tanuki/plugins`, `packages/core/tanuki/tools` and `BUILTIN_TOOLS` in `packages/core/tanuki/schema/bot.py`. Check the input schema and implementation for the operation's limits.
- **Registered.** Trace the consuming application’s entry point to `Tanuki.register` in `packages/core/tanuki/app.py`. Check registration conditions and plugin startup settings.
- **Available to this bot.** Follow `PluginRegistry.open_turn` into the plugin. Check what the assigned connection contributes. Trace plugin tools and skill precedence through `BotTurnService.take_turn` in `packages/core/tanuki/services/bot_turn.py`, and compare the built-in tools with the bot's configuration.
- **Allowed for this request.** For `Tool` subclasses, follow selection and invocation in `packages/core/tanuki/tools/base.py` and `packages/core/tanuki/tools/toolbox.py`. Check the participants' access and what the provider account can do on the target resource.
- **Visible in the dashboard.** Trace the control back to the response that populates it. For workflow triggers, actions and runners, follow `packages/core/tanuki/plugins/automation/workflows/capabilities.py` into the registered providers and check the current user's access.

Cite the deciding code or configuration. If only the checkout is available, name the deployment facts still needed. Recommend a change only for a confirmed gap.
