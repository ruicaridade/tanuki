# Slack

Enable `slack` and set `TANUKI_PUBLIC_URL` and `TANUKI_SECRET_KEY`. Grant access to a workspace with a Slack app configuration refresh token, connect the bot to that workspace and finish installing its Slack app. Tanuki receives signed Slack events at `POST /events/slack`.

## Failed replies

If Slack is unreachable or limits the rate, Tanuki tries a reply again after 10 seconds, one minute and five minutes. It gives up at once when Slack refuses the message, as it does for an archived channel or a message that is too long. An admin can retry either kind from `POST /hook-failures/{id}/retry`.

Slack may have posted the reply when the connection drops or it reports an internal error. Tanuki never sends those again. Check the conversation, then close the failure with `POST /hook-failures/{id}/resolve`.

In both cases the bot [tells the person](../../README.md#telling-people-about-failures) in the same conversation a minute later, and `bot.reply.failed` appears in [Activity](../../interfaces/activity/README.md). A workflow can use that event as a trigger to alert someone elsewhere.

Messages a bot or workflow posts to another conversation follow the same retry rules. A final failure appears in Activity as `slack.message.failed`, which can also start a workflow. The person who asked for it is told in their own conversation.

## Workflow delivery

For [workflow delivery](../../automation/workflows/README.md), set `plugin` to `slack` and supply a Slack channel link or a workspace and channel ID pair such as `T123/C456` as the target. Include the thread timestamp to post in a specific thread.
