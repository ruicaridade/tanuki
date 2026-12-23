# Browser

List `browser` in `TANUKI_PLUGINS` and add `browser` to the bot’s tools. Core needs AWS credentials that may use Amazon Bedrock AgentCore Browser.

The bot uses Playwright in a remote browser session. Set `TANUKI_BROWSER_IDENTIFIER` to select a browser instead of the default `aws.browser.v1`. See [browser settings](src/settings.rs) for session, navigation and action timeouts.

The browser opens only public `http` and `https` pages. Core refuses private addresses, `localhost` and names ending in `.local`, `.internal` or `.localhost`, and leaves a page that leads to one or embeds one. It checks again after reading a page and drops what it read if the page moved meanwhile. It checks the address, not what a name resolves to, so give a custom browser with access to a private network its own network rules.

Core drives the browser with [playwright-rs](https://docs.rs/playwright-rs), which runs Playwright's own Node.js driver. No local browser is needed.

Building the crate downloads the driver, about 90 MB, into `playwright-rust` in the user's cache. The build compares each download with a checksum pinned in `playwright-rs` and fails on a mismatch. When the server runs on another machine or from an image, copy the folder that holds `node` and `package` there and set `PLAYWRIGHT_DRIVER_PATH` to it. That Node.js needs `libstdc++` and `libatomic`, and slim Debian images lack the second, so install `libatomic1`. Set `PLAYWRIGHT_SKIP_DRIVER_DOWNLOAD=1` for builds that never open a browser.

## Get the driver without building

The released binaries come without the driver. On Linux x64, download its two parts and check them before unpacking:

```sh
curl -fLO https://registry.npmjs.org/playwright-core/-/playwright-core-1.65.2.tgz
curl -fLO https://nodejs.org/dist/v26.13.1/node-v26.13.1-linux-x64.tar.gz

sha256sum --check --strict <<'SUMS' || exit 1
7430e43aaff66666975cef27e2268c670d79ad35da50215e654d9cb7be53643e  playwright-core-1.65.2.tgz
518674de2b621728a5e4486f5fb3b7d2900bb3cc4aa97969edaa463db99f9778  node-v26.13.1-linux-x64.tar.gz
SUMS

mkdir playwright-driver
tar -xzf playwright-core-1.65.2.tgz -C playwright-driver
tar -xzf node-v26.13.1-linux-x64.tar.gz -C playwright-driver --strip-components=2 node-v26.13.1-linux-x64/bin/node
```

Set `PLAYWRIGHT_DRIVER_PATH` to `playwright-driver`. These versions belong to `playwright-rs` 0.22.0. For another version or platform, take the versions and checksums from `build.rs` and `src/build_support/driver_urls.rs` in that release, and compare them with `npm view playwright-core@<version> dist.integrity` and Node.js's `SHASUMS256.txt`.
