# Claude Code

Runs bots on Claude models through the official `claude` program, with the account that each bot's owner signs in to. It is a [model provider](../../README.md#adding-a-model-provider), so it runs in the [worker](../../../crates/worker/README.md).

```sh
export TANUKI_WORKER_PROVIDER=claude_code
export TANUKI_WORKER_TURNS=4
export TANUKI_CLAUDE_CODE_HOME=/data
```

| Variable | Default | Meaning |
| --- | --- | --- |
| `TANUKI_CLAUDE_CODE_HOME` | required | Where the logins are kept, one folder per bot |
| `TANUKI_CLAUDE_CODE_PROGRAM` | `claude` | The program to start |

The `worker` target of [`images/Dockerfile`](../../../images/Dockerfile) has the program. The worker asks it which models it offers, so `TANUKI_WORKER_MODELS` can be left out.

## Signing in

A bot's owner signs in on the bot's profile in the dashboard, with a Claude subscription, an Anthropic Console account or an organization's single sign-on. The program makes the link, and the owner pastes the code it gives them. Then the program stores the login in the bot's folder and renews it by itself. Tanuki passes on the link and the one-time code, and never reads the login.

Run one worker for each runtime, because the logins are on its disk. Raise `TANUKI_WORKER_TURNS` instead of adding workers, keep `TANUKI_CLAUDE_CODE_HOME` on storage that outlives the worker, and treat a backup of it like a password. Signing out or deleting the bot erases its folder.

Whether a plan may be used this way is between its owner and Anthropic.

## How it works

The program only talks to the model. Its own tools, settings files, memory, hooks and sessions are off. The worker's agent loop offers it the bot's tools and runs each call itself, so approvals, recovery and limits are the same as for every other model. Bots don't get Claude Code's own tools, such as web search.

A conversation keeps its process for up to 30 minutes, which keeps the prompt cache warm. When the process is gone, a new one gets the conversation as a transcript.

Fast thinking uses low effort and deep thinking uses high.

## Changing the program's version

The logins of all bots are on the worker's disk, so a message must never make the program read a file. Claude Code replaces `@/path` in a message with that file, so the provider switches that off in two ways: it denies the `Read` tool and disables attachments. `make test-programs` checks this with the `claude` and `codex` programs on your `PATH`, a fake API and no login. CI runs it with the versions that [`images/Dockerfile`](../../../images/Dockerfile) pins. Run it yourself when you use another version.
