# Tanuki dashboard SDK

Install this folder as a local npm dependency in a plugin project, or run `npm pack` here and install the tarball. The package provides TypeScript declarations and a Vite build helper. The dashboard supplies the runtime, React and React Query.

Export a default `defineExtension(...)` from your entry module. See [Memory](../../../../capabilities/memory/dashboard/extension.tsx) for a lazy bot tab and [the contract](index.d.ts) for pages, channels, commands and other contributions. Use `useWorkspace()` for the current user and `request` for same-origin API calls. Import scoped CSS alongside your components. Shared controls follow the dashboard theme. The shell shows a page's title. Add to its title bar with `PageCrumb` and `PageActions`, and put tabs or filters in `PageToolbar`.

Use this Vite configuration in the plugin project.

```js
import { extensionConfig } from '@tanuki/dashboard/vite'

export default extensionConfig('dashboard/extension.tsx', 'dist')
```

Run `vite build` before compiling the crate for release. Use a dedicated output directory because Vite clears it. Embed that directory, including the generated manifest, and return it from the role `DashboardFrontend`, as [Memory](../../../../capabilities/memory/src/lib.rs) does.

```rust
#[derive(Embed)]
#[folder = "dist"]
#[allow_missing = true]
struct Dashboard;

impl DashboardFrontend for MyPlugin {
    fn dashboard_assets(&self) -> DashboardAssets {
        DashboardAssets::of::<Dashboard>()
    }
}
```

Enable the plugin and restart Tanuki. The host dashboard build stays unchanged.

Only enable trusted packages. Extensions run with the dashboard's privileges. Compiled assets are static and must contain no secrets. Return `DashboardAssets::of::<Dashboard>().admin_only()` to show the extension only to admins. Its files stay readable to anyone who knows their address, because a browser sends no token when it imports a script. Always authorize operations in the owning API.

The page can connect only to Tanuki. Reach other services through your plugin’s own routes.

## Slots

Add controls to a named slot or replace its default content. The slot owner defines the context. For example, install the [workflow declarations](../../../../automation/workflows/dashboard/sdk) alongside this SDK to extend its editors.

```tsx
import { defineExtension } from '@tanuki/dashboard'
import type {} from '@tanuki/workflow-slots'
import { FolderPicker } from './FolderPicker'

export default defineExtension({
  contributions: {
    'workflows.trigger.editor': {
      mode: 'replace',
      order: 10,
      when: ({ trigger }) => trigger?.plugin === 'files',
      component: FolderPicker,
    },
  },
})
```

Declare your own slots in a shared type package by augmenting `SlotMap`. Other plugins can import those types independently.

```tsx
import { ExtensionSlot } from '@tanuki/dashboard'

declare module '@tanuki/dashboard' {
  interface SlotMap {
    'reports.toolbar': { reportId: string }
  }
}

export const Toolbar = ({ reportId }: { reportId: string }) => (
  <ExtensionSlot name="reports.toolbar" context={{ reportId }}>
    <span>Report actions</span>
  </ExtensionSlot>
)
```

Each slot accepts one contribution or an array. Matching contributions sort by ascending order (default 100), plugin name, then declaration order. The first replacement wins. The slot's children are the default and return if the replacement throws. All matching append contributions follow. Keep permissions, validation and required warnings outside replaceable content.
