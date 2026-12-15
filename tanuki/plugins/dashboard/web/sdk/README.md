# Tanuki dashboard SDK

Install this folder as a local npm dependency in a plugin project, or run `npm pack` here and install the tarball. The package provides TypeScript declarations and a Vite build helper. The dashboard supplies the runtime, React and React Query.

Export a default `defineExtension(...)` from your entry module. See [Memory](../../../memory/dashboard/extension.tsx) for a lazy bot tab and [the contract](index.d.ts) for pages, commands and other contributions. Use `useWorkspace()` for the current user and `request` for same-origin API calls. Import scoped CSS alongside your components. Shared controls follow the dashboard theme.

Use this Vite configuration in the plugin project.

```js
import { extensionConfig } from '@tanuki/dashboard/vite'

export default extensionConfig('src/extension.tsx', 'my_plugin/dist')
```

Run `vite build` before building the Python wheel. Use a dedicated output directory because Vite clears it. Package that directory, including the generated manifest. Implement `dashboard_assets` on the plugin as in [MemoryPlugin](../../../memory/plugin.py), then install and enable the plugin and restart Tanuki. The host dashboard build stays unchanged.

Only enable trusted packages. Extensions run with the dashboard's privileges. Compiled assets are static and must contain no secrets. Set `admin_only=True` on `DashboardAssets` to limit discovery to admins. Always authorize operations in the owning API.
