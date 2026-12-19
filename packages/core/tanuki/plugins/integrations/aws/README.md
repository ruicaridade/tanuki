# AWS credentials for bot turns

Install `tanuki[aws]` and register `AwsPlugin(roles={bot_id: role_arn})`. Use a bot UUID as the key. Core must be able to assume the mapped role through STS.

For each mapped bot, the plugin issues temporary credentials in Core. The remote worker protocol does not carry the plugin environment or secrets, so enabling this plugin does not give the worker shell AWS access. Unmapped bots receive nothing from this plugin. Set `TANUKI_AWS_REGION` to choose the region and `TANUKI_AWS_MAX_SESSION_DURATION` to cap the session at 900 to 3,600 seconds.
