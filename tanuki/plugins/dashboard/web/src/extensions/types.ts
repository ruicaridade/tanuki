import type { ComponentType } from 'react'
import type { LucideIcon } from 'lucide-react'
import type { Bot, Workspace } from '@/api'
import type { Connection, FieldSchema, Values } from '@/connections/api'
export type Route = { item?: string; action?: string }
export type PageProps = Route & { workspace: Workspace }
export type Layout = 'standard' | 'split' | 'canvas'
export type Page = {
  key: string
  title: string
  icon: LucideIcon
  order?: number
  visible?: (workspace: Workspace) => boolean
  layout?: Layout | ((route: Route) => Layout)
  component: ComponentType<PageProps>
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
export type ConnectionProps = { workspace: Workspace; connection: Connection }
type BotProps = { bot: Bot; workspace: Workspace }
export interface DashboardExtension {
  visible?: (workspace: Workspace) => boolean
  pages?: Page[]
  commands?: (workspace: Workspace) => { group: string; items: Command[] }[]
  header?: ComponentType<{ workspace: Workspace }>
  botAction?: ComponentType<BotProps>
  botTab?: { title: string; component: ComponentType<BotProps>; visible?: (bot: Bot) => boolean }
  connectionPanel?: ComponentType<ConnectionProps>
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
