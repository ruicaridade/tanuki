# Tanuki

Tanuki is a Rust framework for building AI bots that respond to messages, react to events and run scheduled workflows. Give each bot a role, connect the tools it can use and choose where its model runs.

## Install

On a Linux server with Docker, 2 GB of free memory, 10 GB of free disk and a domain name that points to it:

```sh
curl -fsSL https://github.com/ruicaridade/tanuki/releases/latest/download/install | bash
```

It runs Tanuki in containers, gets a certificate and tells you how to sign in. It shows what it will change and asks first. If you already have a proxy on that server, add `-s -- --behind-proxy`. To try Tanuki on a laptop, add `-s -- --local`:

```sh
curl -fsSL https://github.com/ruicaridade/tanuki/releases/latest/download/install | bash -s -- --local
```

Run the same command again to upgrade. You can [check the script first](deploy/helm/tanuki/README.md#check-the-script-first), read [what it sets up](deploy/compose), or [use Helm](deploy/helm/tanuki/README.md#install-with-helm) on a Kubernetes cluster.

## How it works

A message, a change in another service or a timer can start a workflow. **Core** records the event and checks which bots and workflows subscribed to it. A workflow can act directly or ask a bot to make a decision.

```mermaid
flowchart LR
    A([Message]) --> C
    B([Service event]) --> C
    S([Schedule]) --> C
    C["Core<br/>Record and match"] --> W[Workflow]
    C --> T[Bot turn]
    W --> T
    W --> A1([Action])
    T --> R([Reply])
```

## Inside a bot turn

**Workers** run the model. Each bot has a computer of its own, an isolated container with a disk that keeps its files. A worker claims a turn that matches its models and isolation settings. They talk to Core over HTTP, so they can run on other machines.

```mermaid
sequenceDiagram
    participant C as Core
    participant R as Worker
    participant M as Model
    R->>C: Claim a compatible turn
    C-->>R: Instructions, skills and session state
    R->>M: Ask what to do
    opt The model needs a Tanuki tool
        M-->>R: Request a tool
        R->>C: Call the tool via MCP
        C->>C: Authorize and run
        C-->>R: Tool result
        R->>M: Continue with the result
    end
    M-->>R: Answer
    R->>C: Answer, usage and updated state
    C->>C: Save the turn and trigger delivery
```

Core keeps the event history and checkpoints completed work. If a workflow is interrupted, it can resume from a checkpoint. If a write may already have reached another service, Tanuki flags it for review before retrying.

[Get started](crates/core) · [Run workers](crates/worker) · [Explore plugins](plugins) · [Deploy with Docker](deploy/compose) or [Kubernetes](deploy/helm/tanuki) · [Releases](https://github.com/ruicaridade/tanuki/releases)

Tanuki is available under the [Apache License 2.0](LICENSE).
