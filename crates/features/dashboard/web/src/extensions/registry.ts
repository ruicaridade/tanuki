import { installed, safely } from './loader'
import type { Workspace } from '@/api'
import type { Conversations, DashboardExtension, Page, Route } from './types'
const modules = import.meta.glob<DashboardExtension>(
  ['../../../../*/dashboard/index.tsx', '../../../../../../plugins/*/*/dashboard/index.tsx'],
  { eager: true, import: 'default' },
)
const core = import.meta.glob<DashboardExtension>('../*/index.tsx', { eager: true, import: 'default' })
const entries = [
  ...Object.entries(core).map(([path, extension]) => ({
    name: path.split('/').at(-2)!,
    builtin: true,
    styles: [] as string[],
    extension,
  })),
  ...Object.entries(modules).map(([path, extension]) => ({
    name: path.split('/').at(-3)!,
    builtin: false,
    styles: [] as string[],
    extension,
  })),
]
export const extensionsFor = (workspace: Workspace) =>
  [
    ...entries,
    ...installed(workspace).filter((item) => !entries.some((entry) => entry.name === item.name)),
  ].filter(
    ({ builtin, name, extension }) =>
      (builtin || workspace.plugins.includes(name)) &&
      safely(name, () => extension.visible?.(workspace) ?? true, false),
  )
export const extensionFor = (workspace: Workspace, name: string) =>
  extensionsFor(workspace).find((entry) => !entry.builtin && entry.name === name)?.extension
export const channelsFor = (workspace: Workspace) =>
  extensionsFor(workspace)
    .flatMap(({ name, extension: { channel } }) => (channel ? [{ name, ...channel }] : []))
    .sort((a, b) => a.title.localeCompare(b.title))
export const pagesFor = (workspace?: Workspace) => {
  const entriesForUser = workspace ? extensionsFor(workspace) : entries
  const pages = entriesForUser.flatMap(({ extension }) => extension.pages ?? [])
  return pages
    .filter(
      (page, index) =>
        pages.findIndex((other) => other.key === page.key) === index &&
        (!workspace || safely(page.key, () => page.visible?.(workspace) ?? true, false)),
    )
    .sort((a, b) => (a.order ?? 100) - (b.order ?? 100) || a.key.localeCompare(b.key))
}
const settings: Conversations = {
  bot: (name) => ['bots', name],
  team: (name) => ['teams', name],
}
export const conversationPaths = (pages: Page[]) =>
  pages.find((page) => page.conversations)?.conversations ?? settings
export const resolvePage = (pages: Page[], key = '', route: Route = {}) => {
  const alias = pages.find((page) => safely(page.key, () => page.alias?.(key, route), false))
  const requested = alias ?? pages.find((page) => page.key === key)
  const page = requested ?? pages.find((page) => page.key === 'home') ?? pages[0]!
  const props = alias ? { item: route.item } : requested ? route : {}
  const layout = safely(
    page.key,
    () => (typeof page.layout === 'function' ? page.layout(props) : page.layout),
    undefined,
  )
  return { page, props, layout }
}
export const prefetchPage = (workspace: Workspace, key?: string, route?: Route) => {
  const { page, props } = resolvePage(pagesFor(workspace), key, route)
  safely(page.key, () => page.prefetch?.(props, workspace), undefined)
}
export const preloadPage = async (key?: string, route?: Route) => {
  const { page, props } = resolvePage(pagesFor(), key, route)
  await page.preload?.(props).catch(() => undefined)
}
