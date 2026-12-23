# Browser

Build the server with the `browser` feature, list `browser` in `TANUKI_PLUGINS` and add `browser` to the bot’s tools. Core needs AWS credentials that may use Amazon Bedrock AgentCore Browser.

The bot uses Playwright in a remote browser session. Set `TANUKI_BROWSER_IDENTIFIER` to select a browser instead of the default `aws.browser.v1`. See [browser settings](src/settings.rs) for session, navigation and action timeouts.

Core drives the browser with [playwright-rs](https://docs.rs/playwright-rs), which runs Playwright's own Node.js driver. Building the crate downloads the driver into the user's cache. To use it from an image, copy that folder into the image and set `PLAYWRIGHT_DRIVER_PATH` to it. Set `PLAYWRIGHT_SKIP_DRIVER_DOWNLOAD=1` for builds that never open a browser. No local browser is needed.
