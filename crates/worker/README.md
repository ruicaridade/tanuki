# Tanuki worker

`tanuki-worker` claims bot turns from Core, runs them and reports back. It connects outbound to the [remote harness](../../plugins/harnesses/remote/README.md), so it needs no open port. It keeps nothing on disk: files and commands live on [the bot's computer](../../plugins/infrastructure/computers/README.md). Run the commands below from the repository root.

## Start a worker

Register a pool in Core with a token and a list of model IDs, as in [`TANUKI_RUNTIMES`](../../plugins/harnesses/remote/README.md), then give the worker the same values.

```sh
export TANUKI_WORKER_URL=https://core.example
export TANUKI_WORKER_TOKEN="$POOL_TOKEN"
export TANUKI_WORKER_MODELS='["example.model-v1"]'
cargo run --release --package tanuki-worker
```

This runs the `pydantic-ai` harness on Bedrock. It is built on [Rig](https://github.com/0xPlaygrounds/rig); the name is kept from the Python worker, because Core stores it. Give the AWS credentials and region to the worker only. In a bot's profile, select `bedrock:<model-id>`. Start a new conversation when you switch runtimes.

| Variable | Default | Meaning |
| --- | --- | --- |
| `TANUKI_WORKER_URL` | required | Core's origin, over HTTPS or loopback |
| `TANUKI_WORKER_TOKEN` | required | The pool's secret, at least 32 characters |
| `TANUKI_WORKER_MODELS` | required | A JSON array of model IDs, without the runtime name |
| `TANUKI_WORKER_HARNESS` | `pydantic-ai` | `pydantic-ai`, `claude` or `codex` |
| `TANUKI_WORKER_NAME` | set by the harness | The runtime name that routes turns here |
| `TANUKI_BEDROCK_READ_TIMEOUT` | `900` | Seconds to wait for Bedrock |
| `RUST_LOG` | `info` | Log levels |

On SIGTERM the worker finishes its current turn, claims nothing more and exits. On Ctrl-C it interrupts the turn. Core offers an interrupted `pydantic-ai` turn to another worker, but fails a Claude or Codex turn because it can't tell what already ran.

## Cargo features

| Feature | Adds |
| --- | --- |
| `bedrock` | The `pydantic-ai` harness and Bedrock models. On by default |

A worker for Claude or Codex doesn't need it, so build it with `--no-default-features`.

## Named runtimes

A bot selects a runtime through its model ID, `<runtime>:<model>`. The names default to `bedrock` for the `pydantic-ai` harness, `claude` for Claude Code and `codex` for Codex. To change one, set the same name on the Core pool and in `TANUKI_WORKER_NAME`. Use up to 63 lowercase letters, digits, hyphens or underscores, starting with a letter.

Two runtimes can offer the same model. Give each its own token.

```sh
TANUKI_WORKER_NAME=research TANUKI_WORKER_TOKEN="$RESEARCH_TOKEN" tanuki-worker
TANUKI_WORKER_NAME=engineering TANUKI_WORKER_TOKEN="$ENGINEERING_TOKEN" tanuki-worker
```

Only workers registered for the selected runtime can claim its turns. Replicas share a name and a token. Use separate names when bots need different accounts or regions. The name only controls routing; `TANUKI_WORKER_HARNESS` picks the implementation.

## Shell and file tools

The `pydantic-ai` harness offers `shell`, `read`, `write`, `edit` and the search tools, which run on the bot's computer. The first one that a turn uses wakes it. Claude Code and Codex use their own tools there.

- A command stops after 120 seconds unless the bot asks for more, up to an hour.
- `background` starts a command that keeps running after the turn. The bot gets its process group and the file with its output, so it can look at it or stop it later, also from another conversation.
- The model sees the first 10,000 and the last 20,000 characters of a long output, and the name of the file on the computer that has all of it.
- The file tools can read `.git`, `.env` files, `*.pem`, `*.key` and anything named `secrets*`, but not change them. A bot with the shell can still do both.
- Skills are copied to the computer for the turn, so the bot can read and run what they contain.

The worker itself runs no command for a bot. Other processes of its account can't read its memory or environment, so it leaves no core dumps. This doesn't hold against root, so run the worker as another user.

## Build your own worker

The `Harness` trait decides how a turn runs. `RigHarness`, `Claude` and `Codex` implement it.

Use the crate as a library to choose them yourself, for example to map thinking levels to a model's own request fields and to set prices.

```rust
use std::sync::Arc;
use std::time::Duration;

use rust_decimal::Decimal;
use tanuki_worker::harnesses::rig::RigHarness;
use tanuki_worker::models::{
    BedrockChoice, BedrockModels, Price, Pricing, ReasoningStyle, aws_configuration,
};
use tanuki_worker::settings::WorkerSettings;
use tanuki_worker::worker::{RuntimeWorker, Shutdown};

#[tokio::main]
async fn main() -> tanuki_worker::Result<()> {
    let settings = WorkerSettings::from_environment()?;
    let configuration = aws_configuration(Duration::from_secs(900)).await;

    let choice = BedrockChoice::new("example.model-v1", ReasoningStyle::ReasoningEffort);
    let models = BedrockModels::new(&configuration).with_choices([choice]);
    let price = Price {
        input: Decimal::from(3),
        cache_read: Decimal::new(3, 1),
        cache_write: Decimal::new(375, 2),
        output: Decimal::from(15),
    };
    let pricing = Pricing::new([("example.model-v1".to_owned(), price)]);
    let harness = RigHarness::new(models).with_pricing(pricing);

    let worker = RuntimeWorker::new(settings, Arc::new(harness))?;
    worker.serve(&Shutdown::default()).await;
    Ok(())
}
```

Cancel `Shutdown::draining` to finish the current turn and stop, or `Shutdown::stopping` to interrupt it. The worker checks its harness before it claims anything. For another model provider, implement `Models` and return a `ChatModel` around any [Rig](https://github.com/0xPlaygrounds/rig) completion model.

### Models that are too new

The worker reads a model's context window, its limits and its price from the catalogues of [Rig](https://github.com/0xPlaygrounds/rig) and [genai-prices](https://github.com/pydantic/genai-prices). A new model is often missing from them. Name a similar one with `like`, and the worker uses its facts, and its price until the catalogue has one:

```rust
BedrockChoice::new("example.model-v2", ReasoningStyle::Reasoning).like("example.model-v1")
```

`with_efforts` changes the effort a model gets for fast and deep thinking, `medium` and `xhigh` by default. A model that neither catalogue knows is treated as having a context window of 200,000 tokens.

## Conversations and recovery

The `pydantic-ai` harness drives Rig's `AgentRun` and stores conversations as Rig messages. A checkpoint holds those messages and the harness's own counters, never the `AgentRun` itself, because Rig only reads a run saved by the same run format. The harness rebuilds the run from the messages instead, so a turn survives a worker upgrade.

Rig's message format has no version number and has changed between releases. `tests/fixtures/rig/saved.json` records the format in use. If a Rig upgrade fails the test that reads it, keep the file and convert the old format when a conversation is loaded.

Conversations and unfinished turns saved by the Python worker still open. `src/harnesses/rig/python_sessions.rs` converts them, and can be deleted once none are left. A Python worker can't continue a conversation this worker has saved.

The harness sends Core a checkpoint before each model request and after each response that calls tools. Another worker can then continue the turn. On resume, it repeats an unfinished call to a Core tool with the same call ID, so Core can return the result it already has. Any other unfinished tool is reported to the model as interrupted. See [recovery](../../plugins/harnesses/remote/README.md#recovery) for Core's side. A new `pydantic-ai` harness must keep these rules, because Core rejects a tool call without a checkpoint or a call ID.

A conversation that fills 70% of the model's context window is summarized, and its latest messages are kept as they are.

## Prices

The `pydantic-ai` harness estimates each request's cost from the [genai-prices](https://github.com/pydantic/genai-prices) catalogue. Core uses the estimates for spending limits and the dashboard. A model the catalogue doesn't know has no price, which is common for new Bedrock models. Set one with `Pricing`, in dollars per million tokens, as above. The key is the model ID from the worker's list, and your price wins over the catalogue.

## Claude Code and Codex

Both clients run on the bot's computer, which has them installed. The worker only drives them, so it needs no login and no client of its own. Register the pool in Core with its own token and models, start the worker and [sign in on the bot's Computer tab](../../plugins/infrastructure/computers/README.md#claude-code-and-codex).

```sh
TANUKI_WORKER_HARNESS=claude tanuki-worker
TANUKI_WORKER_HARNESS=codex tanuki-worker
```

Claude Code starts without its settings files. Codex starts without the apps and plugins of the ChatGPT account, so a bot can't reach services that its owner never connected in Tanuki. Both keep their session history on the computer's disk.

The clients call Core's tools through a socket on the computer. The calls travel back over the connection that drives the client, so no token for them is on the computer. Messages that arrive during a turn reach the client after its next tool call.

## Kubernetes

See [deploying workers](../../charts/tanuki/README.md) for scaling, draining and revocation.

## Telemetry

Core traces each attempt and tool call, so set `OTEL_EXPORTER_OTLP_ENDPOINT` there. The worker reports usage as the turn runs and a total with the result. Core reconciles the two and records partial usage when a turn fails. The numbers come from the provider, and work a native client does outside Tanuki isn't counted. Don't use them for billing.
