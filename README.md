# Tanuki

Tanuki is a Python framework for building AI bots that react to events, run on schedules and resume interrupted workflows. Your application chooses the models, tools and integrations.

## Setup

Choose a [release](https://github.com/ruicaridade/tanuki/releases) and install its wheel in your Python 3.15+ project. The wheel includes the compiled dashboard and database migrations.

```sh
version=0.1.0
uv add --raw "tanuki @ https://github.com/ruicaridade/tanuki/releases/download/v${version}/tanuki-${version}-py3-none-any.whl"
```

Include the extras your plugins need, for example `tanuki[bedrock,slack]` in place of `tanuki`. Commit `pyproject.toml` and `uv.lock` together and use `uv sync --locked` in deployment builds. To upgrade, run the same command with the new version and review the lockfile changes.

Set `TANUKI_DATABASE_URL` to a PostgreSQL URL using `postgresql+asyncpg`, supply a persistent random `TANUKI_SECRET_KEY` and run `uv run tanuki-migrate`.

```python
from tanuki import ModelPlugin, Tanuki


def create_app(provider: ModelPlugin) -> Tanuki:
    app = Tanuki(plugins=["activity", "chat", "workflows", "dashboard"])
    app.register(plugin=provider)
    return app
```

Use `Tanuki()` with `TANUKI_PLUGINS=activity,chat,workflows,dashboard` to choose installed plugins at deployment. Pass your [model provider](tanuki/lib/plugin.py) to `create_app`. Register an identity plugin for sign-in. Call `app.run()` to start the server or `app.api()` to get the FastAPI application.

## Automation

Enable `schedules` and `workflows` for [one-off and recurring work](tanuki/plugins/schedules/README.md). Enable [outcomes](tanuki/plugins/outcomes/README.md) to track evidence about what happened after a turn.

For [Sentry regressions](tanuki/plugins/sentry/README.md), configure the signed webhook and use an event trigger. Bots can use `notify_on_event` for an event or `schedule_message` for a timer. Both create editable workflows. Fixed messages with ordinary filters need no model at delivery. When a filter cannot express the rule, `notify_on_event` also accepts a `decision` with instructions and examples. An isolated agent then decides whether to send the message.

Every bot-created workflow graph is simulated before saving or activating. The dashboard's Simulate panel and `POST /plugins/workflows/simulate` also accept unsaved graphs. Supply example results and blocked steps to trace conditional branches. The API and `simulate_workflow` tool can check expected output IDs for each case. Automatic examples are bounded. They reject mixed conditional and unconditional inputs on the same output. Structural simulation runs no models or external actions. Behavioural verification can run the configured model in isolation, including for a plain scheduled turn.

In the workflow editor, choose **Automatic maintenance** to let the bot check and repair a workflow against a saved goal. Update that goal when you change the intended behaviour. **Manual maintenance** keeps failure notices on and turns off sampled audits and repairs. Editing a workflow preserves its original creator category. New dashboard workflows start in manual mode.

The [runtime watchdog](tanuki/plugins/schedules/README.md#runtime-watchdog) checks scheduled runs, manual runs, matched plugin events and conversation workflows. A bot can revise its automation against the saved user request. Independent examples test the original and proposed revisions with external effects disabled. Changes that can expand scope require approval. The creator receives a private notice when recovery needs review or reaches a limit. For a service outage the watchdog waits for subsequent runs when possible and sends one notice per ongoing incident. The dashboard keeps missed occurrences visible. [Sampled audits](tanuki/plugins/schedules/README.md#sampled-audits) check for silent mistakes on unfamiliar inputs. **Workflows → Health** shows failures, notices, repairs, live confirmations and model spending across revisions.

A workflow or scheduled turn can keep named checkpoints with `read_workflow_state` and `write_workflow_state`. Each entry belongs to one bot in one workflow and holds up to 16,000 characters. Write the last read revision, starting at zero. Reconcile a conflict using the current value and revision. Deleting the workflow clears its entries. Keep delivery receipts separate from pending attempts. These entries cannot make a remote write atomic.

Bot owners can read or replace a policy with `GET` or `PUT /bots/{name}/controls`. Omitted values reset to defaults on replacement. An example policy is shown below.

```json
{
  "paused": false,
  "hourly_requests": 50,
  "daily_requests": 300,
  "hourly_usd": "1.50",
  "daily_usd": "10",
  "approval_tools": ["schedule_message"]
}
```

Limits count model calls since policy creation over rolling windows. A request reserves a slot before it starts. Each outstanding call reserves estimated spend using the model price, input size and output allowance. Without a price the estimate is $0.10. Known charges replace estimates and confirmed rejections release the reserved dollars. Uncertain charges retain their estimate through the rolling window. Estimates can differ from actual billing. Interactive turns have queue priority over scheduled and workflow turns.

Pausing stops work at the next check before a turn, model request, tool, workflow step or bot-owned external write. An in-flight operation can finish. Pausing rejects pending approvals. Resuming leaves recurring schedules in place and does not replay skipped work.

List pending tool calls with `GET /bots/{name}/approvals`. Review the exact arguments and send `{"approved":true}` or `{"approved":false}` to `PUT /bots/{name}/approvals/{approval_id}`. Decisions expire after 24 hours. The gate applies to named model tools. For fixed deliveries, gate `schedule_message`, `notify_on_event`, `create_workflow` and `activate_workflow`. Already active workflows do not call those tools at delivery time.

## Extending Tanuki

Clone this repository alongside your app and point your coding agent at [AGENTS.md](AGENTS.md). The [repository skills](.agents/skills) guide it through the source and [existing plugins](tanuki/plugins) to build your extension.

## Deploy

Build your application's image and run one worker. Stop the previous worker before applying migrations. For Kubernetes, use the [Helm chart](charts/tanuki) with your image and [settings](charts/tanuki/values.yaml).

## Development

Install uv, Node.js 24, Docker and Helm. Run `make setup`, then `make db` and `make migrate` for local PostgreSQL. Use `make check` to verify changes and `make build` to package Tanuki with the [dashboard](tanuki/plugins/dashboard/README.md).

## Releases

Every push to `main` that passes CI publishes a wheel and a source distribution on GitHub Releases. The tag points to the commit that was built. Pull requests build both packages without publishing.

During early access, [pyproject.toml](pyproject.toml) records the base version `0.1.0`. CI counts first-parent commits since `v0.1.0` to set the patch number in the build. Reruns keep the same version. A push with multiple commits or a failed build can leave gaps. Applications stay on their pinned release until you upgrade them.
