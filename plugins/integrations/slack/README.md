# Slack

Enable `slack` and set `TANUKI_PUBLIC_URL` and `TANUKI_SECRET_KEY`. Grant access to a workspace with a Slack app configuration refresh token, connect the bot to that workspace and finish installing its Slack app. Tanuki receives signed Slack events at `POST /events/slack`.

## Who a bot answers

The first time someone writes, Tanuki uses the email address in their Slack profile to find their account. It does so only for full members of the workspace. Guests, people from other workspaces, deactivated users, bots and people with an unconfirmed address have no account, and the bot tells them so. On Enterprise Grid, a member of any workspace in the organization counts where that workspace is listed on their profile.

Mentions such as `@channel`, `@here` and user groups notify nobody when a bot writes them. Mentions of people and channels work.

When a public channel becomes private, Tanuki emits `slack.channel.restricted`, and [Memory](../../capabilities/memory/README.md) stops showing what was said there to other conversations.

## Installing and removing apps

Finish creating an app within ten minutes, because Slack checks the events address during that time. A bot asked in a channel to connect another one sends the install link as a message that only the person who asked can see.

Removing a bot or a workspace also deletes its apps in Slack. When Slack refuses, Tanuki keeps the app and its workspace, shows the reason under **Connections** and emits `slack.app_deletion.failed`. It tries again for a removed bot each time it starts. To remove a workspace after fixing the cause, such as an expired configuration token, update its grant and remove it again.

## Failed replies

If Slack is unreachable or limits the rate, Tanuki tries a reply again after 10 seconds, one minute and five minutes. It gives up at once when Slack refuses the message, as it does for an archived channel or a message that is too long. An admin can retry either kind from `POST /hook-failures/{id}/retry`.

Slack may have posted the reply when the connection drops or it reports an internal error. Tanuki never sends those again. Check the conversation, then close the failure with `POST /hook-failures/{id}/resolve`.

In both cases the bot [tells the person](../../README.md#telling-people-about-failures) in the same conversation a minute later, and `bot.reply.failed` appears in [Activity](../../interfaces/activity/README.md). A workflow can use that event as a trigger to alert someone elsewhere.

Messages a bot or workflow posts to another conversation follow the same retry rules. A final failure appears in Activity as `slack.message.failed`, which can also start a workflow. The person who asked for it is told in their own conversation.

## Workflow delivery

For [workflow delivery](../../automation/workflows/README.md), set `plugin` to `slack` and supply a Slack channel link or a workspace and channel ID pair such as `T123/C456` as the target. Include the thread timestamp to post in a specific thread.
