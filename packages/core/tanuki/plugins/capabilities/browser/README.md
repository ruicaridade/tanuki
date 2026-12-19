# Browser

Install `tanuki[browser]`, enable `browser` and add `browser` to the bot’s tools. The worker needs access to Amazon Bedrock AgentCore Browser.

The bot uses Playwright in a remote browser session. Set `TANUKI_BROWSER_IDENTIFIER` to select a browser instead of the default `aws.browser.v1`. See [browser settings](settings.py) for session, navigation and action timeouts.
