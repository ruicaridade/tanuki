# Browser

List `browser` in `TANUKI_PLUGINS` and add `browser` to the bot’s tools. Core needs AWS credentials that may use Amazon Bedrock AgentCore Browser.

The bot uses Playwright in a remote browser session. Set `TANUKI_BROWSER_IDENTIFIER` to select a browser instead of the default `aws.browser.v1`. See [browser settings](src/settings.rs) for session, navigation and action timeouts.

The browser opens only public `http` and `https` pages. Core refuses private addresses, `localhost` and names ending in `.local`, `.internal` or `.localhost`, and leaves a page that leads to one. It checks the address, not what a name resolves to, so give a custom browser with access to a private network its own network rules.

Core drives the browser with [playwright-rs](https://docs.rs/playwright-rs), which runs Playwright's own Node.js driver. No local browser is needed.

Building the crate downloads the driver, about 90 MB, into `playwright-rust` in the user's cache. When the server runs on another machine or from an image, copy the folder that holds `node` and `package` there and set `PLAYWRIGHT_DRIVER_PATH` to it. That Node.js needs `libstdc++` and `libatomic`, and slim Debian images lack the second, so install `libatomic1`. Set `PLAYWRIGHT_SKIP_DRIVER_DOWNLOAD=1` for builds that never open a browser.
