---
name: tanuki-plugins
description: Use when writing or extending a Tanuki plugin, adding an integration or model provider, or exposing a new tool to bots.
---

# Build a plugin

## Choose the extension point

Identify who initiates the action, whose credentials it uses and who consumes the result. Look for an existing plugin in `plugins`, or one of Tanuki's own features in `crates/features`, that owns that relationship.

A plugin is a program of its own in any language, with a `plugin.json`. It can have tools, a connection, skills, events, hooks, schedules, routes, dashboard pages, chat and tables. A model provider is a crate that a worker links. Only a change to one of Tanuki's own parts belongs in `crates/features`, which has [a guide of its own](../../../crates/features/README.md).

## Follow one working path

Start from the closest example. [`dice`](../../../examples/folder/plugins/dice) is the smallest, and [`notes`](../../../examples/folder/plugins/notes) adds a table, a route and a page. In Rust, copy Datadog for a connected service, Linear for one that writes, and Telegram for a chat service. Read the matching section of the [plugin guide](../../../plugins/README.md) before the code.

Trace a comparable plugin from its `plugin.json` through its program to one observable result. In Core, `crates/core/src/hosted` reads the manifest and calls the program.

- **Connected service.** Trace a connection through `crates/core/src/services/connection.rs` and `crates/core/src/tools/turn.rs`. Decide which settings belong to the connection and which narrow access for an individual bot.
- **Tool.** Compare a sibling tool's declaration with how `crates/core/src/mcp/toolbox.rs` runs it. Decide whether the model needs a result in this turn or a later event can deliver it.
- **Model provider.** Follow the guide's section on model providers and `plugins/models/bedrock`. It depends on `tanuki-provider`, is linked into a worker's `main` and needs no change in Core.
- **Other provider.** Find where the consumer selects a provider. Check when resources open and who closes them on failure.
- **Chat service.** Declare `chat`, and `channels` when bots should write elsewhere in it. Never add a send tool: bots speak through `send_message`. Settle credentials, accounts and public addresses with the guide's section on connecting a chat service. Core writes the failure messages.
- **Incoming event.** Follow `crates/core/src/routers/events.rs` into a similar source. Identify where it verifies the sender, parses the payload and identifies repeat deliveries.
- **Skills.** Put them in `skills/` next to `plugin.json`. Check that the bot's Skills tab agrees with its next turn with and without a connection.
- **Dashboard.** A bundled plugin exports its pages from `dashboard/index.tsx`. One outside this repository ships built files in `pages/`, written with the [SDK](../../../crates/features/dashboard/web/sdk/README.md). Trace the plugin's route with the access it declares.

Put a bundled plugin in `plugins/integrations/<name>`, and one outside this repository in the `plugins` of [the user's own folder](../../../examples/folder/README.md#plugins). Enable it when that is in scope. Otherwise, report the change that enables it.

## Run it

Run the plugin before finishing. The guide's section on [bundling and running it](../../../plugins/README.md#bundling-and-running-it) starts the host next to Core. Use a local server in place of the outside service. Cover the normal case, a repeated delivery, a forged request, a person without access and a service that is down.

Run `cargo xtask prepare` after changing a query and `cargo xtask check` before finishing.
