# Tanuki worker

`tanuki-worker` claims bot turns from Core, runs them and reports back. It connects outbound to the [remote harness](../../plugins/harnesses/remote/README.md), so it needs no open port. The worker itself keeps nothing on disk: files and commands live on [the bot's computer](../../plugins/infrastructure/computers/README.md). Run the commands below from the repository root.

## Start a worker

Register a pool in Core with a name and a token, as in [`TANUKI_RUNTIMES`](../../plugins/harnesses/remote/README.md), then give the worker the same token and a [model provider](#model-providers).

```sh
export TANUKI_WORKER_URL=https://core.example
export TANUKI_WORKER_TOKEN="$POOL_TOKEN"
export TANUKI_WORKER_PROVIDER=bedrock
export TANUKI_WORKER_MODELS='["example.model-v1"]'
cargo run --release --package tanuki-server --bin tanuki-worker
```

Every turn runs on one agent loop, built on [Rig](https://github.com/0xPlaygrounds/rig), whichever provider answers it. Give the provider's credentials to the worker only. The worker tells Core which models it offers when it connects, and a bot's profile then lists them as `<runtime>:<model-id>`. Start a new conversation when you switch runtimes.

| Variable | Default | Meaning |
| --- | --- | --- |
| `TANUKI_WORKER_URL` | required | Core's origin, over HTTPS or loopback |
| `TANUKI_WORKER_ALLOW_HTTP` | `false` | Allow plain HTTP to another address. Only for a private container network that nobody else is on |
| `TANUKI_WORKER_TOKEN` | required | The pool's secret, at least 32 characters |
| `TANUKI_WORKER_PROVIDER` | required | The name of a model provider linked into this binary |
| `TANUKI_WORKER_MODELS` | the provider's own list | A JSON array of [models to offer](#models) |
| `TANUKI_WORKER_NAME` | the provider | The runtime name that routes turns here |
| `TANUKI_WORKER_TURNS` | `1` | How many turns run at once |
| `RUST_LOG` | `info` | Log levels |

A provider reads its own settings. The bundled ones are [Bedrock](../../plugins/models/bedrock/README.md), [Claude Code](../../plugins/models/claude_code/README.md), [Codex](../../plugins/models/codex/README.md) and [OpenAI-compatible services](../../plugins/models/openai_compatible/README.md), such as OpenRouter and Ollama.

On SIGTERM the worker finishes its current turn, claims nothing more and exits. On Ctrl-C it interrupts the turn. Core offers an interrupted turn to another worker.

## Models

An entry of `TANUKI_WORKER_MODELS` is a model ID, or a description that people and bots see when they choose a model:

```json
[
  "example.model-v1",
  {
    "model_id": "example.model-v2",
    "name": "Example 2",
    "summary": "Good with tools and quick to answer.",
    "best_for": "Most bots.",
    "alternatives": [{ "name": "Example 1", "difference": "Cheaper, and weaker at long tasks." }]
  }
]
```

Set `deprecated` on a model that only existing bots should keep. An ID that the provider describes keeps that description. Leave the variable out to offer everything the provider lists. A worker offers at most 500 models.

Core remembers what a pool offered, so its models stay listed while its workers are offline. The last worker to connect decides the list of its pool, so workers that share a token must offer the same models. Give others a pool of their own.

## Named runtimes

A bot selects a runtime through its model ID, `<runtime>:<model>`. The worker's name must match the `name` of the runtime in Core. Use up to 63 lowercase letters, digits, hyphens or underscores, starting with a letter.

Two runtimes can offer the same model. Give each its own token.

```sh
TANUKI_WORKER_NAME=research TANUKI_WORKER_TOKEN="$RESEARCH_TOKEN" tanuki-worker
TANUKI_WORKER_NAME=engineering TANUKI_WORKER_TOKEN="$ENGINEERING_TOKEN" tanuki-worker
```

Only workers registered for the selected runtime can claim its turns. Replicas share a name and a token. Use separate names when bots need different accounts or regions.

## Shell and file tools

The agent loop offers `shell`, `read`, `write`, `edit` and the search tools, which run on the bot's computer. The first one that a turn uses wakes it.

- A command stops after 120 seconds unless the bot asks for more, up to an hour.
- `background` starts a command that keeps running after the turn. The bot gets its process group and the file with its output, so it can look at it or stop it later, also from another conversation.
- The model sees the first 10,000 and the last 20,000 characters of a long output, and the name of the file on the computer that has all of it.
- The file tools can read `.git`, `.env` files, `*.pem`, `*.key` and anything named `secrets*`, but not change them. A bot with the shell can still do both.
- Skills are copied to the computer for the turn, so the bot can read and run what they contain.

The worker itself runs no command for a bot. Other processes of its account can't read its memory or environment, so it leaves no core dumps. This doesn't hold against root, so run the worker as another user.

## Model providers

A model provider is a crate that implements `Provider` from [`tanuki-provider`](../provider) and names itself with `provider!`. The [plugin guide](../../plugins/README.md#adding-a-model-provider) shows a complete one. It can live in any repository. The binary decides which ones it holds:

```rust
use std::process::ExitCode;

use {tanuki_bedrock as _, tanuki_example as _};

#[tokio::main]
async fn main() -> ExitCode {
    tanuki_worker::run().await
}
```

To configure a provider in code, pass it to `serve`:

```rust
let settings = WorkerSettings::from_environment()?;
let provider = Arc::new(Example::new(key));

tanuki_worker::serve(settings, provider).await
```

`serve` stops on the same signals as the binary. For full control use `RuntimeWorker` with a `Shutdown`: cancel `draining` to finish the current turn and stop, or `stopping` to interrupt it.

## Conversations and recovery

The worker drives Rig's `AgentRun` and stores conversations as Rig messages. A checkpoint holds those messages and the worker's own counters, never the `AgentRun` itself, because Rig only reads a run saved by the same run format. The worker rebuilds the run from the messages instead, so a turn survives a worker upgrade.

Rig's message format has no version number and has changed between releases. `tests/fixtures/rig/saved.json` records the format in use. If a Rig upgrade fails the test that reads it, keep the file and convert the old format when a conversation is loaded.

A provider can read an older format itself through `open_session` and `open_checkpoint`, as [Bedrock](../../plugins/models/bedrock/README.md#python-conversations) does for conversations of the Python worker.

The worker sends Core a checkpoint before each model request and after each response that calls tools. Another worker can then continue the turn. On resume, it repeats an unfinished call to a Core tool with the same call ID, so Core can return the result it already has. Any other unfinished tool is reported to the model as interrupted. See [recovery](../../plugins/harnesses/remote/README.md#recovery) for Core's side. Core rejects a tool call without a checkpoint or a call ID.

A conversation that fills 70% of the model's context window is summarized, and its latest messages are kept as they are. The same happens when the provider refuses a request as too long. If it still doesn't fit, the person is asked to start a new conversation or choose another model.

## Prices

The worker estimates each request's cost from the price that the provider set on the model, in dollars per million tokens, or else from the part of the [genai-prices](https://github.com/pydantic/genai-prices) catalogue that the provider named. Core uses the estimates for spending limits and the dashboard. A model in neither has no price, which is common for new models.

## Providers with accounts

Some providers use an account that belongs to one bot instead of credentials of the worker. The dashboard shows the sign-in on the bot's profile, and Core passes its link and one-time code between the owner and the worker. The login stays in the provider's own folder on the worker, one per bot, and never reaches Core or a bot's computer.

Such a runtime needs exactly one worker, with storage that outlives it, because the logins are on its disk. Set `TANUKI_WORKER_TURNS` to run several turns at once.

## Deploying

See [deploying workers](../../charts/tanuki/README.md) for scaling, draining and revocation.

## Telemetry

Core traces each attempt and tool call, so set `OTEL_EXPORTER_OTLP_ENDPOINT` there. The worker reports usage as the turn runs and a total with the result. Core reconciles the two and records partial usage when a turn fails. The numbers come from the provider. Don't use them for billing.
