# Tanuki

Tanuki is a Python framework for building AI bots that respond to messages, react to events and run scheduled workflows. Give each bot a role, connect the tools it can use and choose where its model runs.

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

**Runtime** workers run the model and manage its workspace. A worker claims a turn that matches its models and isolation settings. **Protocol** defines the messages Core and Runtime exchange, so they can run on different machines.

```mermaid
sequenceDiagram
    participant C as Core
    participant R as Runtime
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

[Get started](packages/core) · [Run workers](packages/runtime) · [Explore plugins](packages/core/tanuki/plugins) · [Deploy](charts/tanuki) · [Releases](https://github.com/ruicaridade/tanuki/releases)
