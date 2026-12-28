import type { ComponentProps, ComponentType, ReactNode, ReactElement } from 'react'
import type { UseInfiniteQueryResult, InfiniteData } from '@tanstack/react-query'
import type { Bot, Workspace, Connection, FieldSchema, Values } from './models'
import type { LucideIcon } from 'lucide-react'
export * from './models'

export type Route = { item?: string; action?: string }
export type PageProps = Route & { workspace: Workspace }
export type Layout = 'standard' | 'full' | 'split' | 'canvas'
export type Conversations = {
  bot: (name: string) => string[]
  team: (name: string) => string[]
}
export type Page = {
  key: string
  title: string
  icon: LucideIcon
  order?: number
  section?: 'work' | 'manage'
  badge?: ComponentType
  conversations?: Conversations
  visible?: (workspace: Workspace) => boolean
  layout?: Layout | ((route: Route) => Layout)
  component: ComponentType<PageProps>
  preload?: (route?: Route) => Promise<unknown>
  prefetch?: (route: Route, workspace: Workspace) => unknown
  skeleton?: ComponentType<Route>
  alias?: (page: string, route: Route) => boolean
}
export type Command = { title: string; icon: LucideIcon; path: string[] }
export type SettingsProps = {
  schema: FieldSchema
  settings: Values
  bots: Bot[]
  saving: boolean
  updateSettings: (next: Values) => void
}
export type Channel = {
  title: string
  description: string
  icon: LucideIcon
  component: ComponentType
  preload?: () => Promise<unknown>
  prefetch?: () => unknown
}
export type ConnectionProps = { workspace: Workspace; connection: Connection }
type BotProps = { bot: Bot; workspace: Workspace }
export interface SlotMap {
  'dashboard.header': { workspace: Workspace }
  'bots.profile.actions': BotProps
  'connections.panels': ConnectionProps
}

export type Contribution<Context> = {
  component: ComponentType<Context>
  when?: (context: Context) => boolean
  order?: number
  mode?: 'append' | 'replace'
}

export type SlotProps<Name extends keyof SlotMap> = {
  name: Name
  context: SlotMap[Name]
  children?: ReactNode
  loading?: ReactNode
}

export function ExtensionSlot<Name extends keyof SlotMap>(props: SlotProps<Name>): ReactElement

export interface DashboardExtension {
  contributions?: {
    [Name in keyof SlotMap]?: Contribution<SlotMap[Name]> | Contribution<SlotMap[Name]>[]
  }
  visible?: (workspace: Workspace) => boolean
  pages?: Page[]
  channel?: Channel
  commands?: (workspace: Workspace) => { group: string; items: Command[] }[]
  botTab?: { title: string; component: ComponentType<BotProps>; visible?: (bot: Bot) => boolean }
  connection?: {
    description: string
    list: () => Promise<{ name: string; subtitle: string }[]>
    create: ComponentType<{ onSaved: (name: string) => void }>
    detail: ComponentType<{ name: string; workspace: Workspace }>
    setup: ComponentType<{ bot: Bot }>
  }
  fields?: {
    credentials?: ComponentType<{ onChange: (value: Values) => void }>
    settings?: ComponentType<SettingsProps>
    hint?: ComponentType<{ settings: Values }>
    summary?: ComponentType<{ settings: Values; edit: () => void }>
  }
}

export function defineExtension(extension: DashboardExtension): DashboardExtension
export function useWorkspace(): Workspace
export function request<T>(path: string, method?: string, body?: unknown): Promise<T>
export function href(...parts: string[]): string
export function go(...parts: string[]): void
export function botPath(bot: Bot): string
export function editable(bot: Bot): boolean
export function label(name: string): string
export function dateTime(iso: string): string
export function usePages<T extends { id: string }>(
  key: string,
  url: string,
  count?: number,
  live?: boolean,
  enabled?: boolean,
): UseInfiniteQueryResult<InfiniteData<T[]>>
export function Button(
  props: ComponentProps<'button'> & {
    variant?: 'default' | 'destructive' | 'outline' | 'secondary' | 'ghost' | 'link'
    size?: 'default' | 'xs' | 'sm' | 'lg' | 'icon' | 'icon-xs' | 'icon-sm' | 'icon-lg'
    asChild?: boolean
  },
): ReactElement
export function Input(props: ComponentProps<'input'>): ReactElement
export function PageCrumb(props: { children: ReactNode }): ReactNode
export function PageActions(props: { children: ReactNode }): ReactNode
export function PageToolbar(props: { children: ReactNode }): ReactNode
export function CardSkeleton(props: { label: string; count?: number }): ReactElement
export function Notice(props: {
  children?: ReactNode
  error?: Error | null
  retry?: () => void
}): ReactElement
