# Slack

Enable `slack` and set `TANUKI_PUBLIC_URL` and `TANUKI_SECRET_KEY`. Grant access to a workspace with a Slack app configuration refresh token, connect the bot to that workspace and finish installing its Slack app. Tanuki receives signed Slack events at `POST /events/slack`.

## Who a bot answers

The first time someone writes, Tanuki uses the email address in their Slack profile to find their account. It does so only for full members of the workspace. Guests, people from other workspaces, deactivated users, bots and people with an unconfirmed address have no account, and the bot tells them so. On Enterprise Grid, a member of any workspace in the organization counts where that workspace is listed on their profile.

Once an account is linked, Tanuki asks Slack again at most once an hour, when the person next writes. Someone who has left the workspace or become a guest then no longer acts under their account. If Slack can't be reached, the last answer holds and Tanuki asks again after five minutes. Someone who was never checked waits until Slack answers.

Mentions such as `@channel`, `@here` and user groups notify nobody when a bot writes them. Mentions of people and channels work.

When a public channel becomes private, Tanuki emits `slack.channel.restricted`, and [Memory](../../capabilities/memory/README.md), [Outcomes](../../automation/outcomes/README.md) and [Activity](../../interfaces/activity/README.md) stop showing what happened there to other conversations. That includes a turn that was still running.

Some history stays where it was:

- A channel that became private while none of its bots were in it keeps its earlier history public, because Slack never told Tanuki.
- A channel that became private before Tanuki had the `narrowed_conversations` table keeps its earlier outcomes and turns public. Its messages moved only if the version running then already handled the event.
- A channel that becomes public again keeps the history from its private time private, and so does anything said there later.

## Installing and removing apps

An install link works once and for 30 minutes. Reload the bot's Slack settings, or ask the bot again, for a new one.

Finish creating an app within ten minutes, because Slack checks the events address during that time. A bot asked in a channel to connect another one sends the install link as a message that only the person who asked can see.

Removing a bot or a workspace also deletes its apps in Slack. Tanuki drops each app's token and secrets at once, so the bot stops reading and posting there, and then asks Slack to delete the app. The workspace disappears from **Connections** when its last app is gone.

When Slack is unreachable, Tanuki tries again after a minute, ten minutes, an hour and six hours. When Slack refuses, or still can't be reached after that, Tanuki emits `slack.app_deletion.failed`, tells the person who asked if they did so in a conversation, and lists the app under **Connections** with the reason. It tries again each time Tanuki starts, when an admin updates the workspace's grant and when someone removes the workspace again. Until then the bot can't get a new app in that workspace.

If Slack will never delete the app, for example because the configuration token's owner has left, an admin can forget the app or the whole workspace under **Connections**. **The app stays in Slack**, and Tanuki can't delete it later. Delete it at [api.slack.com/apps](https://api.slack.com/apps).

## Failed replies

If Slack is unreachable or limits the rate, Tanuki tries a reply again after 10 seconds, one minute and five minutes. It gives up at once when Slack refuses the message, as it does for an archived channel or a message that is too long. An admin can retry either kind from `POST /hook-failures/{id}/retry`.

Slack may have posted the reply when the connection drops or it reports an internal error. Tanuki never sends those again. Check the conversation, then close the failure with `POST /hook-failures/{id}/resolve`.

In both cases the bot [tells the person](../../README.md#telling-people-about-failures) in the same conversation a minute later, and `bot.reply.failed` appears in [Activity](../../interfaces/activity/README.md). A workflow can use that event as a trigger to alert someone elsewhere.

Messages a bot or workflow posts to another conversation follow the same retry rules. A final failure appears in Activity as `slack.message.failed`, which can also start a workflow. The person who asked for it is told in their own conversation.

## Workflow delivery

For [workflow delivery](../../automation/workflows/README.md), set `plugin` to `slack` and supply a Slack channel link or a workspace and channel ID pair such as `T123/C456` as the target. Include the thread timestamp to post in a specific thread.
