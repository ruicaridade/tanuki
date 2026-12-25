# Tanuki worker

`tanuki-worker` claims bot turns from Core, runs them and reports back. It connects outbound to the [remote harness](../../plugins/harnesses/remote/README.md), so it needs no open port. Run the commands below from the repository root.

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
| `TANUKI_WORKER_PLACEMENT` | local | JSON that matches the pool's placement |
| `TANUKI_WORKER_WORKSPACE_DIR` | `workspaces` | Where local workspaces are kept |
| `TANUKI_WORKER_READABLE_PATHS` | `[]` | A JSON array of absolute paths that the bot's shell may also read and run programs from |
| `TANUKI_WORKER_WRITABLE_PATHS` | `[]` | A JSON array of absolute paths that the bot's shell may also change |
| `TANUKI_WORKER_RUNTIME_ARN` | none | The AgentCore Runtime to invoke |
| `TANUKI_BEDROCK_READ_TIMEOUT` | `900` | Seconds to wait for Bedrock |
| `RUST_LOG` | `info` | Log levels |

On SIGTERM the worker finishes its current turn, claims nothing more and exits. On Ctrl-C it interrupts the turn. Core offers an interrupted `pydantic-ai` turn to another worker, but fails a Claude or Codex turn because it can't tell what already ran.

## Cargo features

| Feature | Adds |
| --- | --- |
| `bedrock` | The `pydantic-ai` harness, Bedrock models and the Code Interpreter workspace |
| `agentcore` | The AgentCore Runtime client and host. Includes `bedrock` and is on by default |

A worker for Claude or Codex needs neither, so build it with `--no-default-features`.

## Named runtimes

A bot selects a runtime through its model ID, `<runtime>:<model>`. The names default to `bedrock` for the `pydantic-ai` harness, `claude` for Claude Code and `codex` for Codex. To change one, set the same name on the Core pool and in `TANUKI_WORKER_NAME`. Use up to 63 lowercase letters, digits, hyphens or underscores, starting with a letter.

Two runtimes can offer the same model. Give each its own token and workspace directory.

```sh
TANUKI_WORKER_NAME=research TANUKI_WORKER_TOKEN="$RESEARCH_TOKEN" TANUKI_WORKER_WORKSPACE_DIR=workspaces/research tanuki-worker
TANUKI_WORKER_NAME=engineering TANUKI_WORKER_TOKEN="$ENGINEERING_TOKEN" TANUKI_WORKER_WORKSPACE_DIR=workspaces/engineering tanuki-worker
```

Only workers registered for the selected runtime can claim its turns. Replicas share a name and a token. Use separate names when bots need different accounts, regions or workspaces. The name only controls routing; `TANUKI_WORKER_HARNESS` picks the implementation.

## Isolation

Core decides which placement a turn needs, and [refuses claims](../../plugins/harnesses/remote/README.md) that don't match the pool. Set the pool's exact placement on the worker:

```sh
TANUKI_WORKER_PLACEMENT='{"environment":"agentcore","workspace":"code_interpreter","offline":true}'
```

The pool's token is the trust boundary, so give each placement its own. Offline and ephemeral requirements cover commands. Model and MCP connections still use the network.

A local workspace is a folder that lasts between turns. The Code Interpreter workspace opens a fresh sandbox for each turn and stops it at the end.

On Linux, [Landlock](https://docs.kernel.org/userspace-api/landlock.html) confines the shell and the file tools of a local workspace, and the files that Core reads and writes there:

- It can change its conversation's folder and a temporary folder that lasts for the turn. `HOME` and `TMPDIR` point to the temporary folder.
- It can read and run the system's programs and libraries, and read the few files in `/etc` that they need, such as certificates and `/etc/gitconfig`.
- It can't open anything else. That includes other conversations, the worker's home folder, `/proc`, `/opt` and mounted secrets. `sudo` and other setuid programs don't work either.

Add what your bots need, such as a toolchain in `/opt`, with `TANUKI_WORKER_READABLE_PATHS` and `TANUKI_WORKER_WRITABLE_PATHS`, or with `LocalWorkspace::with_shell_paths` in code. Every conversation shares those paths.

Landlock needs Linux 5.13 or later, and a container's seccomp profile must allow it. Without it the shell can reach whatever the worker's account can. Older kernels also confine less:

| Before Linux | A bot's command can |
| --- | --- |
| 6.2 | Empty any file that the worker may change |
| 6.12 | Signal the worker's processes |
| 7.1 | Connect to any Unix socket that the worker may use, such as a container runtime's |

The worker logs a warning when it starts that names what its kernel leaves open. Don't mount sockets into a worker on an older kernel. There, prefer the Code Interpreter workspace for bots that don't trust each other.

Landlock doesn't limit the network, memory or processor. Use a network policy to keep the shell from private services and from the cloud's metadata address, which hands out the worker's credentials. When bots need stronger isolation, use the Code Interpreter workspace.

Other processes of the same account can't read the worker's memory or environment, so the worker leaves no core dumps. This doesn't hold against root, so run the worker as another user.

The worker removes every `TANUKI_*` variable from the processes it starts. Shell commands in a local workspace inherit only `PATH`, `LANG`, `LC_ALL` and `LC_CTYPE`.

The file tools can read `.git`, `.env` files, `*.pem`, `*.key` and anything named `secrets*`, but not change them. A bot with the shell can still do both.

## Build your own worker

Three traits are the seams, and each comes with implementations to use or copy.

| Trait | Decides | Implementations |
| --- | --- | --- |
| `Environment` | Where the harness runs | `LocalRuntime`, `AgentCoreRuntime` |
| `Harness` | How a turn runs | `RigHarness`, `Claude`, `Codex` |
| `WorkspaceProvider` | Where files and commands live | `LocalWorkspace`, `CodeInterpreter` |

Use the crate as a library to choose them yourself, for example to map thinking levels to a model's own request fields and to set prices.

```rust
use std::sync::Arc;
use std::time::Duration;

use rust_decimal::Decimal;
use tanuki_worker::environments::local::LocalRuntime;
use tanuki_worker::harnesses::rig::RigHarness;
use tanuki_worker::models::{
    BedrockChoice, BedrockModels, Price, Pricing, ReasoningStyle, aws_configuration,
};
use tanuki_worker::settings::WorkerSettings;
use tanuki_worker::worker::{RuntimeWorker, Shutdown};
use tanuki_worker::workspaces::LocalWorkspace;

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
    let workspace =
        LocalWorkspace::new(&settings.workspace_dir).with_shell_paths(settings.shell_paths.clone());
    let harness = RigHarness::new(models, workspace)
        .with_pricing(Pricing::new([("example.model-v1".to_owned(), price)]));

    let worker = RuntimeWorker::new(settings, Arc::new(LocalRuntime::new(harness)))?;
    worker.serve(&Shutdown::default()).await;
    Ok(())
}
```

Cancel `Shutdown::draining` to finish the current turn and stop, or `Shutdown::stopping` to interrupt it. The worker checks its harness and placement before it claims anything. For another model provider, implement `Models` and return a `ChatModel` around any [Rig](https://github.com/0xPlaygrounds/rig) completion model.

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

## AgentCore Runtime

The worker and the AgentCore host are separate processes. On the worker, set an AgentCore placement and `TANUKI_WORKER_RUNTIME_ARN`, and allow it to invoke that runtime. Keep the model credentials on the host.

The host is an `axum` router that you serve on port 8080.

```rust
use std::time::Duration;

use tanuki_worker::environments::agentcore::AgentCoreHost;
use tanuki_worker::harnesses::rig::RigHarness;
use tanuki_worker::models::{BedrockModels, aws_configuration};
use tanuki_worker::workspaces::CodeInterpreter;

#[tokio::main]
async fn main() -> std::io::Result<()> {
    let configuration = aws_configuration(Duration::from_secs(900)).await;
    let harness = RigHarness::new(
        BedrockModels::new(&configuration),
        CodeInterpreter::new(&configuration),
    );
    let host = AgentCoreHost::new(harness, "https://core.example");

    let listener = tokio::net::TcpListener::bind("0.0.0.0:8080").await?;
    axum::serve(listener, host.application()).await
}
```

Keep the host private, behind AgentCore Runtime's authenticated endpoint. It receives the turn's lease and refuses an assignment that doesn't fit its workspace. Only a `PortableHarness` can run there, which excludes Claude and Codex. To run offline workflow steps too, add `.with_workflow(CodeInterpreter::new(&configuration))` and turn on workflow code in Core's Code Interpreter plugin.

## Claude Code and Codex

Register the Claude or Codex pool in Core with its own token and models, then sign in to the client on the worker's account and start the worker.

```sh
TANUKI_WORKER_HARNESS=claude tanuki-worker
TANUKI_WORKER_HARNESS=codex tanuki-worker
```

`claude` or `codex` must be on `PATH`. Tanuki never needs a copy of a login token. Confirm the account and how it is billed, keep a personal subscription's worker for its owner, and use credentials meant for automation on shared hosts.

The worker ignores the account's own settings for either client. Claude Code starts without its settings files. Codex gets a private `CODEX_HOME` in `codex` under `TANUKI_WORKER_WORKSPACE_DIR`, with links to `auth.json` and `sessions` in the account's `CODEX_HOME` or `~/.codex`. The rest of that folder, including `config.toml`, isn't read, and neither is a `.codex` folder in a conversation. Codex also starts without the apps and plugins of the ChatGPT account, so a bot can't reach services that its owner never connected in Tanuki.

Both clients keep their session history on the machine, so run each account on one worker with persistent storage. They need a local environment and workspace.

Landlock doesn't confine these clients. Claude Code writes its login and history in the account's home folder, and Codex runs commands in a sandbox of its own, which can't start inside Landlock. Their commands can read other conversations and the account's files, so use a trusted account or an isolated host.

Each turn gets a temporary folder that only the worker's account can open, with its skills and the token for its tools. It is removed when the turn ends. The token opens only that turn's tools. Messages that arrive during a turn reach the client after its next tool call. Core's tools are offered over MCP, and the credentials behind them stay in Core.

## Kubernetes

See [deploying workers](../../charts/tanuki/README.md) for scaling, persistent sessions, draining and revocation.

## Telemetry

Core traces each attempt and tool call, so set `OTEL_EXPORTER_OTLP_ENDPOINT` there. The worker reports usage as the turn runs and a total with the result. Core reconciles the two and records partial usage when a turn fails. The numbers come from the provider, and work a native client does outside Tanuki isn't counted. Don't use them for billing.
