# Dashboard

Add `dashboard` to `TANUKI_PLUGINS` and open `/plugins/dashboard/` on your Tanuki server. The dashboard runs in the API process. Home, Bots and Connections come with the shell. Home lists every approval you can decide and the latest [status](../../core/README.md#statuses) of each bot. Links in approval notices open it. Enable `chat`, `activity` and `workflows` separately. Each also works without the dashboard.

## Extend the dashboard

Put a default export in `dashboard/index.tsx` in the plugin's folder, which is `crates/features/<name>` or `plugins/<category>/<name>`. The directory name must match the plugin’s name. For example, a plugin named `reports` could add an admin page.

```tsx
import { ChartColumn } from 'lucide-react'
import { lazyPage } from '@/extensions/lazyPage'
import type { DashboardExtension } from '@/extensions/types'

export default {
  visible: ({ user }) => user.admin,
  pages: [{
    key: 'reports',
    title: 'Reports',
    icon: ChartColumn,
    order: 70,
    ...lazyPage(() => import('./Reports').then((module) => module.Reports)),
  }],
} satisfies DashboardExtension
```

Export a React component named `Reports` from `Reports.tsx`. It receives the workspace and the optional `item` and `action` segments of `#/reports/<item>/<action>`. Use a unique page key. The shell supplies navigation, quick search, the title bar and layout, so don't repeat the title on the page. Set `section: 'manage'` to list a settings page under **Settings** in the sidebar, `badge` to a component shown next to the page's name there, `conversations` on the page where people talk to bots and teams, and `preload` to fetch the page's code. The shell calls `preload` with the route of the page someone opens and, once that page has loaded, without one for the rest. Add `prefetch` to request the opened page's data while its code still loads. `lazyPage` from `@/extensions/lazyPage` returns a `component` and its `preload`.

Pages choose a `layout`. The default centres the content, `full` starts right under the title bar for lists, and `split` and `canvas` leave the whole panel to the page. A page with `conversations` isn't listed itself. It returns the path for a bot and for a team, and the sidebar and quick search open those. Fill the title bar with `PageCrumb` for the open item and `PageActions` for buttons. `PageToolbar` adds a row below it for tabs, search and filters. [Activity](../activity/dashboard/Activity.tsx) uses all of them except the crumb.

A plugin that connects bots to a chat service exports a `channel` with a title, description, icon and component instead of a page. The **Channels** page shows one section for each and calls its `preload` and `prefetch` when opened, as [Telegram](../../../plugins/integrations/telegram/dashboard/index.tsx) does.

See [DashboardExtension](web/src/extensions/types.ts) for bot tabs, actions, header controls, commands and connection forms. [Workflows](../workflows/dashboard/extensions.ts) demonstrates how a feature can define its own extension points. [Google Drive](../../../plugins/integrations/google_drive/dashboard/index.tsx) contributes a trigger editor and connection controls.

Run `cargo xtask dashboard` after adding frontend code, or `cargo xtask build` for a release binary with the compiled UI inside. A plugin maintained separately builds its pages with [the SDK](web/sdk/README.md) and ships them in its `pages/` folder. Only bundle trusted code. The shell filters contributions using the registered plugins and current user. Enforce permissions on every API route.

The interface uses Inter in weights 400 to 700. `web/src/fonts` holds the Latin subset from `@fontsource-variable/inter`, cut to those weights with `fonttools varLib.instancer inter-latin-wght-normal.woff2 wght=400:700`.

Keep feature APIs on the owning plugin. If the private dashboard needs an alias, take the role `DashboardRoutes` and return just those authenticated routes from `dashboard_routes()`. The dashboard mounts them under `/plugins/dashboard`. `request` sends every other address, such as `/bots` or `/plugins/reports/…`, through `/plugins/dashboard/api`, which passes it on for signed-in people only. So a proxy only has to expose that one path, and the routes of workers, events and MCP clients stay closed.

## Sign in

For single sign-on, register a public browser client with your OpenID Connect provider. Enable authorization code with PKCE, allow the dashboard origin and register the full callback URL, including the trailing slash. For local development use `http://127.0.0.1:7434/plugins/dashboard/`.

Set `TANUKI_OIDC_BROWSER_CLIENT_ID` alongside the existing issuer and audience. The browser must be able to reach the provider’s discovery and token endpoints. The page’s content security policy lets it connect only to Tanuki and to the origins of the issuer and token endpoint. Use HTTPS outside local development. You can also paste a Tanuki access token. The browser holds the token in memory until reload or sign-out. After a reload, a page that used single sign-on asks the provider for a new token with `prompt=none`, so nobody signs in again while the provider’s session lasts. Signing out also ends the provider’s session if the provider’s discovery document names an `end_session_endpoint`. The person then stays on the provider’s page.

## Access and activity

- People with use access can view a bot, chat and inspect its visible history. Editors can change profiles and workflows. Owners can also share or delete a bot. A switch on the Access tab lets everyone who can sign in use the bot.
- Activity shows events and turn telemetry. Expand a turn for its trigger, duration, usage and trace IDs. Public prompts are visible to people who can use the bot. Editors also see saved automation instructions and private turn metadata. Private messages, conversation identifiers and bot replies are excluded from the Activity API.
- The memory plugin adds a searchable transcript of public messages and your own API chats. It enforces visibility on every request, including searches and individual threads.
- Bots lists every bot you can use with its settings. Connections and plugin tabs appear on the relevant bots.
- The sidebar lists your bots and teams. With [Chat](../chat/README.md) enabled, clicking one opens its shared thread, and **Private** switches to your own. Each browser remembers the choice for each bot and team. The name in the title bar opens the settings. Without Chat, the sidebar opens the settings directly.
- Teams shows who is on each team, what they do there and who leads it. See [who can change a team](../../core/README.md#teams). Each team also lists its [threads](../../core/README.md#team-threads), where you can follow the work and write to the bots.

## System skills

Admins can open **Skills → Install plugin** when the `skill_packages` plugin is enabled. Enter a trusted GitHub repository and, if it contains several plugins, the folder holding `.claude-plugin/plugin.json` or `.codex-plugin/plugin.json`. Private repositories require a fine-grained token with read-only Contents access to that repository and a configured `TANUKI_SECRET_KEY`. Use the plugin menu to replace the token or remove the package.

Choose which skills every bot in this deployment can use. Each turn loads the enabled skills and their bundled files into a read-only library. Deployment and integration skills take precedence, followed by enabled package skills, then the bot's own skills. Tanuki skips symbolic links and does not install hooks, commands or MCP servers. Only enable sources you trust to supply instructions to all bots.

Tanuki checks GitHub hourly. By default it follows the plugin version on the default branch, or each commit for an unversioned plugin. Select **Only follow GitHub Releases** to track the latest stable release instead. A successful refresh keeps selections by skill name and leaves new skills disabled. If a download or validation fails, the previous version remains available.

## Bot skills

In **Bots → Skills**, editors and owners can upload a Markdown file for a custom bot. The YAML header supplies the skill name and tells the model when to use it. For example, save this as `SKILL.md`.

```markdown
---
name: meeting-recap
description: Use when someone asks for decisions and action items from meeting notes.
---

List decisions first. For each action, include the owner and deadline if the notes give them.
```

From the next turn, the model sees the description and optional `when_to_use` text and can load the instructions on demand. Skills apply across the bot’s conversations. A workflow can name a skill in its task. The schedule or event still starts the workflow.

Uploading the same name updates only `SKILL.md`. For a skill with reference files, send the full ZIP to `PUT /bots/{name}/skills/{skill}` with `Content-Type: application/zip`.

## Workflows

Enable `workflows` for the editor and inbox. For headless use, enable it on its own and see `/plugins/workflows` and `/plugins/workflows/capabilities` in the API reference.

Code steps require a sandbox that enables workflow code. The editor shows its isolation, network policy and timeout. Only admins who own all participating bots can activate a workflow with code.

Open the trigger card to search by source, event or field. Choose a schedule or an event and add optional filters. All filters must match. Use **Add agent** or **Add output** to place a block, or use **+ Agent** and **+ Output** on a card to attach a step directly. Drag headers to snap cards to the grid and drag between dots to connect them. Click a line to disconnect it. **Arrange** lays out branches automatically. In List mode, open a card’s inputs to select its sources.

Use **Save draft** to keep a connected graph while setting up accounts, filters and destinations. A draft has no subscriptions or scheduled runs. **Activate** checks the configuration and starts the workflow in one transaction. If activation fails, the saved draft stays available.

For schedules and Drive watches, bot owners can select **Slack** in an output card. Use the Slack web client link for a channel or enter `T…/C…` with an optional `/1234567890.123456` thread timestamp. The first bot posts the full result. A fixed thread takes precedence. For a file the same bot created from that channel, Tanuki can reuse the originating thread while the source events are available. A separate upload has a different file ID and goes to the configured channel. Choose a destination authorised for every result.

An agent can send its result to several steps. A step with multiple inputs waits for all of them to finish successfully and receives their results in connection order. Workflows allow up to 128 steps and cannot contain loops. You need edit access to every bot in the workflow.

Schedules and event triggers can start several agents in parallel and send results to the workflow creator’s inbox. Conversation triggers start one agent, which can branch. Private conversations keep results within the original bot. Only the first agent can reply at the source when the plugin supports it.

Event triggers watch bots you can edit. Chat messages, thread changes and notifications are scoped to their owner. Workspace events require admin access. Agents get the event type, time and listed fields. They never receive private messages through these triggers. Workflow agent turns do not trigger turn watchers. A workflow cannot restart itself from its own steps in the same event chain.

Schedules use local time in the selected time zone or a five-field cron expression. **Run now** queues a real run with the bots’ connected tools. Moving cards preserves the subscription. Changing the execution plan replaces it, stops pending handoffs from the old plan and makes the editor the new creator.

## Keyboard

Press `Ctrl+K` or `⌘K` to search bots, pages and commands. Press `G` and then a page's letter to open it, as shown next to its name in the search. `/` moves to the search field of the current page.

## Development

The server compiles without the dashboard and answers `/plugins/dashboard/` with a 503 until it is built. Run `cargo xtask setup` once and `cargo xtask dashboard` before starting the server. A debug build reads the built files from disk, and a release build embeds them. For hot reload, run `npm run --prefix crates/features/dashboard/web dev` alongside the API. Register the development server’s callback URL too if using single sign-on.

The UI uses React, TypeScript, Tailwind, shadcn/ui and React Flow. Open **Appearance** to switch palettes and choose light, dark or system mode. Preferences stay in this browser. To experiment with a theme, edit the shadcn variables in [theme.css](web/src/theme.css). Use [shared components](web/src/components/ui) and semantic Tailwind utilities such as `bg-card` and `text-foreground` so pages and plugins follow the active palette.

Bots appear as characters, cut out from their avatars by [Character](web/src/ui/Character.tsx). It lends a page the colour of a bot's backdrop as `--character`.

The server reports registered observers, trigger fields, reply support and active bot connections. New observers get a generic filter editor. Registered non-conversation events appear automatically, except internal steps and scheduler ticks. An event can list safe scalar fields in `trigger_fields`, including nested paths such as `issue.project`. These fields are available both as filters and as agent input. A UUID `bot_id` automatically scopes events to editors of the source bot. Events without one are admin-only. Register a dedicated trigger editor or bot tab by plugin name in [the extension registry](web/src/extensions/registry.ts). Keep data access and authorization in the owning plugin’s API. The browser loads only bundled extension code.
