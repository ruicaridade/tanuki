# Slack

Install `tanuki[slack]` and enable `slack`. Grant access to a workspace with a Slack app configuration refresh token, connect the bot to that workspace and finish installing its Slack app. Tanuki receives signed Slack events at `POST /events/slack`.

For [workflow delivery](../../automation/workflows/README.md), set `plugin` to `slack` and supply a Slack channel link or a workspace and channel ID pair such as `T123/C456` as the target. Include the thread timestamp to post in a specific thread.
