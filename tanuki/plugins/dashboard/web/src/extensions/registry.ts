import type { Workspace } from '@/api'
import type { DashboardExtension, Page, Route } from './types'
const modules = import.meta.glob<DashboardExtension>('../../../../*/dashboard/index.tsx', {
  eager: true,
  import: 'default',
})
const core = import.meta.glob<DashboardExtension>('../*/index.tsx', { eager: true, import: 'default' })
const entries = [
  ...Object.entries(core).map(([path, extension]) => ({
    name: path.split('/').at(-2)!,
    builtin: true,
    extension,
  })),
  ...Object.entries(modules).map(([path, extension]) => ({
    name: path.split('/').at(-3)!,
    builtin: false,
    extension,
  })),
]
export const extensionsFor = (workspace: Workspace) =>
  entries.filter(
    ({ builtin, name, extension }) =>
      (builtin || workspace.plugins.includes(name)) && (extension.visible?.(workspace) ?? true),
  )
export const extensionFor = (workspace: Workspace, name: string) =>
  extensionsFor(workspace).find((entry) => !entry.builtin && entry.name === name)?.extension
export const pagesFor = (workspace?: Workspace) => {
  const entriesForUser = workspace ? extensionsFor(workspace) : entries
  const pages = entriesForUser.flatMap(({ extension }) => extension.pages ?? [])
  return pages
    .filter(
      (page, index) =>
        pages.findIndex((other) => other.key === page.key) === index &&
        (!workspace || (page.visible?.(workspace) ?? true)),
    )
    .sort((a, b) => (a.order ?? 100) - (b.order ?? 100) || a.key.localeCompare(b.key))
}
export const resolvePage = (pages: Page[], key = '', route: Route = {}) => {
  const alias = pages.find((page) => page.alias?.(key, route))
  const requested = alias ?? pages.find((page) => page.key === key)
  const page = requested ?? pages.find((page) => page.key === 'bots') ?? pages[0]!
  const props = alias ? { item: route.item } : requested ? route : {}
  const layout = typeof page.layout === 'function' ? page.layout(props) : page.layout
  return { page, props, layout }
}
