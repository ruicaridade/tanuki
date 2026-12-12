# Dashboard

Open `/plugins/dashboard/` on your Tanuki server. The dashboard runs as a plugin in the same process as the API. Remove its registration in `tanuki/main.py` to disable it. Existing subscriptions and DBOS schedules continue running without the dashboard.

## Sign in

For single sign-on, register a public browser client with your OpenID Connect provider. Enable authorization code with PKCE, allow the dashboard origin and register the full callback URL, including the trailing slash. For local development use `http://127.0.0.1:7434/plugins/dashboard/`.

Set `TANUKI_OIDC_BROWSER_CLIENT_ID` or Helm’s `oidc.browserClientId` alongside the existing issuer and audience. The browser must be able to reach the provider’s discovery and token endpoints. Use HTTPS outside local development. You can also paste a Tanuki access token. The browser holds the token in memory until reload or sign-out.

## Access and activity

- People with use access can view a bot, chat and inspect its visible history. Editors can change profiles and workflows. Owners can also share or delete a bot. Built-in profiles are read-only.
- Activity includes public conversations, your own API chats and schedules you created for bots you can still use. Private conversations from other plugins stay private. Events show bot changes and visible turn metadata. Search filters the loaded activity, and Load more retrieves older entries.
- The memory plugin adds a searchable transcript of public messages and your own API chats. It enforces visibility on every request, including searches and individual threads.
- The Plugins page shows registered plugins and the connections available to your bots. Credentials stay on the server.

## Workflows

Choose a trigger, a bot and an output. Drag the card headers to arrange the canvas. Click a line to disconnect it, then drag between the dots or choose Connect steps. List mode provides the same settings on smaller screens.

A workflow is a Tanuki subscription. The dashboard stores its title, notification title and layout separately. Saving a change to the trigger, task or delivery replaces the subscription in one transaction and makes the editor the new creator. Layout changes preserve the subscription. Run now queues a real scheduled turn and can use the bot’s connected tools.

Schedules use local time in the selected time zone or a five-field cron expression. Dashboard notification shows the most recent 40 completed results from current notification schedules in the creator’s inbox. Activity retains visible runs while the corresponding events remain in the event store. Other triggers can reply at their source when the plugin supports it.

## Development

Run `make setup`, `make migrate` and `make run` from the repository root with PostgreSQL running. To rebuild just the frontend, use `make dashboard`. For hot reload, run `npm run --prefix tanuki/plugins/dashboard/web dev` alongside Tanuki. Register the development server’s callback URL too if using single sign-on.

The UI uses TypeScript, Preact’s React compatibility layer, Tailwind, shadcn/ui components and React Flow. The server reports registered observers, trigger fields, reply support and active bot connections. New observers get a generic filter editor. Register a dedicated trigger editor or bot tab by plugin name in [the extension registry](web/src/extensions/registry.tsx). Keep data access and authorization in the owning plugin’s API. The browser loads only bundled extension code.
