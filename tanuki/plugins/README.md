# Bundled plugins

Import a plugin from `tanuki.plugins.<category>.<name>`. Each category is a Python subpackage. Register plugins individually with their existing names. For example, `Tanuki(plugins=["chat", "memory"])` enables two plugins from different categories.

| Subpackage | Plugins |
| --- | --- |
| `harnesses` | [PydanticAI](harnesses/pydantic_ai/README.md), [Remote](harnesses/remote/README.md) |
| `models` | [Amazon Bedrock](models/bedrock/README.md) |
| `interfaces` | [Activity](interfaces/activity/README.md), [Chat](interfaces/chat/README.md), [Dashboard](interfaces/dashboard/README.md) |
| `automation` | [Outcomes](automation/outcomes/README.md), [Schedules](automation/schedules/README.md), [Workflows](automation/workflows/README.md) |
| `capabilities` | [Browser](capabilities/browser/README.md), [Memory](capabilities/memory/README.md), [Skill packages](capabilities/skill_packages/README.md) |
| `integrations` | [AWS](integrations/aws/README.md), [Datadog](integrations/datadog/README.md), [GitHub](integrations/github/README.md), [Google Drive](integrations/google_drive/README.md), [Linear](integrations/linear/README.md), [Sentry](integrations/sentry/README.md), [Slack](integrations/slack/README.md) |
| `identity` | [Cloudflare Access](identity/cloudflare_access/README.md), [OpenID Connect](identity/oidc/README.md) |
| `infrastructure` | [Archive](infrastructure/archive/README.md), [Code Interpreter](infrastructure/code_interpreter/README.md) |

## Choosing a harness

[Bedrock](models/bedrock/README.md) registers [PydanticAI](harnesses/pydantic_ai/README.md) automatically. Applications using another harness can omit PydanticAI. The category is part of the Python import path. Registered plugin names and model IDs stay the same.

A [HarnessPlugin](../lib/plugin.py) runs a turn. It can offer its own models through `models()` or accept models from a `ModelPlugin` that declares its harness class. Tanuki resolves `<plugin>:<model>` through the [model catalog](../lib/model_catalog.py). Register a configured harness explicitly if it needs constructor arguments. Otherwise Tanuki creates one instance per required harness when building the API.

[Core](../services/bot_turn.py) prepares the instructions, binds tools, opens plugin resources and passes a [HarnessTurn](../lib/harness.py) to the harness. During a conversation, call `await turn.steer()` between steps that can accept new input. Core records the decision and restores participants on replay. An isolated turn has no steering, conversation history or tools and may request a structured output.

Return a [HarnessResult](../schema/harness.py) with output, usage, new transcript messages and JSON state for the next turn. Core records the harness name alongside that state and passes only the payload back to the same harness. Start a new session to switch harnesses.

## External tools

[Grant an MCP client access to bot tools](../tools/README.md).

## Usage reporting

Core owns [telemetry](../../packages/runtime/README.md#telemetry). Harnesses return usage data with their results.
