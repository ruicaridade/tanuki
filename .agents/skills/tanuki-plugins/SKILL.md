---
name: tanuki-plugins
description: Use when writing or extending a Tanuki plugin, adding an integration or model provider, or exposing a new tool to bots.
---

# Build a plugin

## Choose the extension point

Identify who initiates the action, whose credentials it uses and who consumes the result. Look for an existing plugin in `plugins`, or one of Tanuki's own features in `crates/features`, that owns that relationship.

A plugin can be [a program of its own](../../../plugins/README.md#a-plugin-as-its-own-program) in any language, with a `plugin.json`: tools, a connection, skills, events, hooks, schedules, routes, chat and tables. Copy [`dice`](../../../examples/folder/plugins/dice) or `plugins/integrations/datadog`, or `plugins/integrations/linear` for one that writes. Write a Rust crate for a dashboard page in your own folder, a model provider or another role that the guide doesn't list for programs.

For a crate, read the relevant roles in `crates/tanuki/src/plugin`. A plugin depends on the `tanuki` crate, or a model provider on `tanuki-provider`, and never on `tanuki-core` or `tanuki-worker`. Search each candidate role for an implementation and a consumer. For example, `rg -n -w WorkflowAction crates plugins` shows both where an action is offered and how a workflow uses it. Choose the smallest combination that covers the behaviour.

## Follow one working path

Start from the closest example. [`notes`](../../../examples/folder/plugins/notes) is the smallest with a table, tools, a route and a page. Copy Memory for tools and storage, Datadog for a connected service as a program of its own, and the [pager example](../../../crates/testing/examples/pager.rs) for a chat service. Read the matching section of the [plugin guide](../../../plugins/README.md) before the code.

Trace a comparable plugin from its `#[plugin]` declaration through its dependencies to one observable result. Follow each applicable role.

- **Connected service.** Trace a connection through `crates/core/src/services/connection.rs` and `crates/core/src/tools/turn.rs`. Decide which settings belong to the connection and which narrow access for an individual bot.
- **Tool.** Compare a sibling tool's declaration with how `crates/core/src/mcp/toolbox.rs` runs it. Decide whether the model needs a result in this turn or a later event can deliver it.
- **Model provider.** Follow the guide's section on model providers and `plugins/models/bedrock`. It depends on `tanuki-provider`, is linked into a worker's `main` and needs no change in Core.
- **Other provider.** Find where the consumer selects a provider. Check when resources open and who closes them on failure.
- **Chat service.** Combine `EventSource`, `TurnSource`, `Observer` and `ReplyChannel`, and add `Channels` when bots should write elsewhere in it. Never add a send tool: bots speak through `send_message`. Settle credentials, accounts and public addresses with the guide's section on receiving messages. Core writes the failure messages, so post them unchanged.
- **Incoming event.** Follow `crates/core/src/routers/events.rs` into a similar source. Identify where it verifies the sender, parses the payload and identifies repeat deliveries.
- **Skills.** Follow `Plugin::skills` through `GlobalSkills` in `crates/tanuki/src/skills.rs`. Compare Workflows with Google Drive to choose which bots should see each folder. For skills loaded from storage, trace `SkillProvider` on Skill packages. Check that the bot's Skills tab agrees with its next turn with and without a connection.
- **Dashboard.** Follow a bundled page such as Workflows through `web/src/extensions/registry.ts`, or `DashboardFrontend` on Memory through `src/extensions.rs`, both in `crates/features/dashboard`. Build pages outside this repository with the [SDK](../../../crates/features/dashboard/web/sdk/README.md). Trace the feature's API with the dashboard disabled, then check the UI with the feature enabled and disabled. Keep authorization on the owning API.

Link a bundled plugin in `crates/server`. A plugin outside this repository belongs in the `plugins` of [the user's own folder](../../../examples/folder/README.md#plugins-and-model-providers), whose build links it, or is linked by the consuming application's own `main`. Enable it when that is in scope. Otherwise, report the change the consumer needs. Verify where the new capability appears when enabled and what happens when its plugin or required access is absent.

## Run it

Rehearse the plugin before finishing. [`Rehearsal`](../../../crates/testing/src/rehearsal.rs) starts Core in one process with a new database, a scripted model and an admin. Run `cargo xtask database` once, then:

```sh
TANUKI_TEST_DATABASE_URL=postgres://tanuki:tanuki@127.0.0.1:5432/postgres \
  cargo run -p tanuki-testing --example pager
```

It prints the events that happened and what each room received. Write a similar example for your plugin and leave it uncommitted, with a local server standing in for the service. Cover the normal case, a repeated delivery, a forged request, a person without access, a failing model and a service that is down.

Run `cargo xtask prepare` after changing a query and `cargo xtask check` before finishing.
