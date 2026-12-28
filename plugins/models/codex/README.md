# Codex

Runs bots on OpenAI models through the official `codex` program, with the ChatGPT account that each bot's owner signs in to. It is a [model provider](../../README.md#adding-a-model-provider), so it runs in the [worker](../../../crates/worker/README.md).

```sh
export TANUKI_WORKER_PROVIDER=codex
export TANUKI_WORKER_TURNS=4
export TANUKI_CODEX_HOME=/data
```

| Variable | Default | Meaning |
| --- | --- | --- |
| `TANUKI_CODEX_HOME` | required | Where the logins are kept, one folder per bot |
| `TANUKI_CODEX_PROGRAM` | `codex` | The program to start |

The [`tanuki-worker` image](../../../deploy/helm/tanuki/README.md#images) has the program. The worker asks it which models it offers, so `TANUKI_WORKER_MODELS` can be left out.

## Signing in

A bot's owner signs in on the bot's profile in the dashboard. It shows a link and a code to enter there. Then the program stores the login in the bot's folder and renews it by itself. Tanuki passes on the link and the code, and never reads the login.

Run one worker for each runtime, because the logins are on its disk. Raise `TANUKI_WORKER_TURNS` instead of adding workers, keep `TANUKI_CODEX_HOME` on storage that outlives the worker, and treat a backup of it like a password. Signing out or deleting the bot erases its folder.

Whether a plan may be used this way is between its owner and OpenAI.

## How it works

The worker talks to `codex app-server`. The program only talks to the model. Its own tools, apps, plugins, memory and history are off. The worker's agent loop offers it the bot's tools and runs each call itself, so approvals, recovery and limits are the same as for every other model. Bots don't get Codex's own tools.

A conversation keeps its process for up to 30 minutes, which keeps the prompt cache warm. When the process is gone, a new one gets the conversation as a transcript.

Codex reports the tokens of a request only after it has received the results of the tools that the request called. That usage is counted with the next request, and is missing when a turn ends on a tool call. Don't rely on a spending limit alone for these bots.

The program says which reasoning levels each model has, and those are its thinking levels. `ultra` is left out, because it hands work to agents of its own.

## Changing the program's version

The logins of all bots are on the worker's disk, so a message must never make the program read a file. `cargo xtask test --programs` checks this with the `codex` program on your `PATH`, a fake API and no login. CI runs it with the version that [`deploy/docker/Dockerfile`](../../../deploy/docker/Dockerfile) pins. Run it yourself when you use another version.
