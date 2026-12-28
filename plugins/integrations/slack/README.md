# Slack

Turn Slack on in the dashboard, or list `slack` in `TANUKI_PLUGINS`. It runs as [a program of its own](../../README.md). Set `TANUKI_SECRET_KEY`. Tanuki needs no public address for Slack, because it connects to Slack over [Socket Mode](https://docs.slack.dev/apis/events-api/using-socket-mode).

## Who a bot answers

The first time someone writes, Tanuki uses the email address in their Slack profile to find their account. It does so only for full members of the workspace. Guests, people from other workspaces, deactivated users, bots and people with an unconfirmed address have no account, and the bot tells them so. On Enterprise Grid, a member of any workspace in the organization counts where that workspace is listed on their profile.

Once an account is linked, Tanuki asks Slack again at most once an hour, when the person next writes. Someone who has left the workspace or become a guest then no longer acts under their account. If Slack can't be reached, the last answer holds and Tanuki asks again after five minutes. Someone who was never checked waits until Slack answers.

Mentions such as `@channel`, `@here` and user groups notify nobody when a bot writes them. Mentions of people and channels work.

When a public channel becomes private, Tanuki emits `slack.channel.restricted`, and [Memory](../../../crates/features/memory/README.md), [Outcomes](../../../crates/features/outcomes/README.md) and [Activity](../../../crates/features/activity/README.md) stop showing what happened there to other conversations. That includes a turn that was still running.

Some history stays where it was:

- A channel that became private while none of its bots were in it keeps its earlier history public, because Slack never told Tanuki.
- A channel that became private before Tanuki had the `narrowed_conversations` table keeps its earlier outcomes and turns public. Its messages moved only if the version running then already handled the event.
- A channel that becomes public again keeps the history from its private time private, and so does anything said there later.

## Installing an app

Each bot has its own Slack app. An admin adds the workspace, and anyone who can edit the bot does the rest in the dashboard:

1. Under **Connections**, add a Slack workspace with the refresh token of an app configuration token. Slack hands those out at the bottom of [api.slack.com/apps](https://api.slack.com/apps).
2. Next to the bot, click **Create Slack app**.
3. Click **Install in Slack**. On the page **OAuth & Permissions**, click **Install to Workspace** and allow it.
4. Copy the **Bot User OAuth Token** from the same page and paste it in the dashboard.

Install the app as the person who made the configuration token, since the app belongs to them. They can add others as collaborators in Slack. When an app needs new permissions it shows as outdated. Install it again and paste its token once more.

Tanuki checks that the token belongs to this app and workspace and has every permission. A bot that is asked to connect another one points to the dashboard. Never paste a token in a conversation.

## Moving an app to Socket Mode

Apps from before Socket Mode received events over a public address, which Tanuki no longer offers. Such a bot can still write, but reads nothing until it has an app token. **Connections** counts these bots, and Tanuki [tells someone](#receiving-events) after five minutes.

1. Open the workspace under **Connections** and click **Open in Slack** next to the bot.
2. Under **Basic Information**, go to **App-Level Tokens** and generate one with the scope `connections:write`.
3. Paste it in the dashboard.

Tanuki then turns Socket Mode on, at about one app a minute, because Slack limits how often apps change. The app needs no new installation. You can remove `slack` from `ingress.eventPlugins` and Slack's paths from your proxy.

Going back to an older release takes the database from before the upgrade. Then turn Socket Mode off in the settings of each app you moved, update the workspace grant, and create the apps again that you made since.

## Receiving events

Tanuki keeps one connection open per app and opens the next before Slack ends one. It stores each event in `slack_received_events` before it acknowledges it, and removes it once Core has it, so nothing it received is lost in a crash. When an app can't connect, the dashboard shows why, the others carry on, and Tanuki tries again after at most a minute. When only a person can fix it, such as a missing or rejected token or Socket Mode turned off, the bot emits `slack.app.disconnected` after five minutes, which can start a workflow. An outage of Slack only shows in the dashboard.

A bot of the workspace that can still write then sends one direct message that names the affected bots. It goes to the person who pasted the bot token when their Tanuki and Slack addresses match, and otherwise to the person whose configuration token added the workspace. Tanuki never writes to a channel instead. If the bot it picks is paused, nobody gets the message.

Each time it connects, Tanuki also checks the bot token. When Slack says that the token was revoked or expired, as after someone removed the app, the bot needs installing again. Any other refusal keeps the token.

While nothing is connected, as when Tanuki is down and for about 45 seconds after Core crashed, it depends on Slack to send events again. Slack [tries three times within about five minutes](https://docs.slack.dev/apis/events-api#retries) for apps with a public address and doesn't say whether that holds for Socket Mode. Messages from a longer outage may never arrive.

## Removing apps

Removing a bot or a workspace also deletes its apps in Slack. Tanuki drops each app's tokens at once, so the bot stops reading and posting there, and then asks Slack to delete the app. The workspace disappears from **Connections** when its last app is gone.

When Slack is unreachable, Tanuki tries again after a minute, ten minutes, an hour and six hours. When Slack refuses, or still can't be reached after that, Tanuki emits `slack.app_deletion.failed`, tells the person who asked if they did so in a conversation, and lists the app under **Connections** with the reason. It tries again each time Tanuki starts, when an admin updates the workspace's grant and when someone removes the workspace again. Until then the bot can't get a new app in that workspace.

If Slack will never delete the app, for example because the configuration token's owner has left, an admin can forget the app or the whole workspace under **Connections**. **The app stays in Slack**, and Tanuki can't delete it later. Delete it at [api.slack.com/apps](https://api.slack.com/apps).

## Writing elsewhere and sharing files

A bot answers where it was asked without a grant. Two permissions start denied, and an owner grants them under **Permissions**:

- `send_slack_message` lets it write in another channel or thread, when it has a subscription to that channel. Rules can limit `team_id`, `channel_id`, `thread_ts` and `text`.
- `send_slack_file` lets it share files from its workspace, up to 10 in a message, 25 MB each and 50 MB together. Rules can limit `path` and `text`. To share a file elsewhere, a bot needs both.

`list_channels` shows a bot the public channels it's subscribed to by ID, with their names. Tanuki remembers a channel's name and privacy for a minute. A channel that becomes private leaves the list at once, and one that Slack won't describe counts as private. The list needs the `channels:read` scope, so an app that was installed before Tanuki asked for it shows as outdated until someone installs it again. Until then its other channels stay off the list, and it can still write to one whose address it was given.

Slack doesn't say which message a file ended up in. Reactions to a message with files therefore don't reach [Outcomes](../../../crates/features/outcomes/README.md), and another bot that answers it can do so only once.

## Failed replies

If Slack is unreachable or limits the rate, Tanuki tries a reply again after 10 seconds, one minute and five minutes. It gives up at once when Slack refuses the message, as it does for an archived channel or a message that is too long. An admin can retry either kind from `POST /hook-failures/{id}/retry`.

Slack may have posted the reply when the connection drops or it reports an internal error. Tanuki never sends those again. Check the conversation, then close the failure with `POST /hook-failures/{id}/resolve`.

In both cases the bot [tells the person](../../README.md#telling-people-about-failures) in the same conversation a minute later, and `bot.reply.failed` appears in [Activity](../../../crates/features/activity/README.md). A workflow can use that event as a trigger to alert someone elsewhere.

Messages a bot or workflow posts to another conversation follow the same retry rules. A final failure appears in Activity as `bot.message.failed`, which can also start a workflow. The person who asked for it is told in their own conversation.

## Workflow delivery

For [workflow delivery](../../../crates/features/workflows/README.md), set `plugin` to `slack` and supply a Slack channel link or a workspace and channel ID pair such as `T123/C456` as the target. Include the thread timestamp to post in a specific thread.
