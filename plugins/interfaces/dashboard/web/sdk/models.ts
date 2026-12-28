export enum Level {
  Use = 'use',
  Edit = 'edit',
  Owner = 'owner',
}
export type Avatar = {
  animal: string
  color: string
  eyes: string
  mouth: string | null
  hat: string | null
  glasses: string | null
  extra: string | null
}
export type Isolation = {
  computer?: 'any' | 'sandbox' | 'vm'
  network?: 'offline' | 'any'
  timeout_seconds?: number | null
}
export type Bot = {
  id: string
  name: string
  display_name: string
  description: string
  level: Level
  open_to_everyone: boolean
  can_join_teams: boolean
  model_id: string | null
  config: { thinking: string | null; builtin_tools: string[]; isolation?: Isolation }
  avatar: Avatar
  portrait: string
  tools: string[]
  connections: string[]
}
export type Extension = { name: string; sdk: number; entry: string; styles: string[] }
export type Workspace = {
  extensions: Extension[]
  logout_path: string | null
  user: { email: string; admin: boolean; id: string }
  bots: Bot[]
  models: {
    name: string
    id: string
    worker_runtime: string | null
    thinking: string[]
    default_thinking: string | null
  }[]
  default_model: string | null
  tools: string[]
  plugins: string[]
}
export type FieldSchema = {
  title?: string
  type?: string | string[]
  format?: string
  description?: string
  default?: unknown
  enum?: (string | null)[]
  anyOf?: FieldSchema[]
  $ref?: string
  $defs?: Record<string, FieldSchema>
  properties?: Record<string, FieldSchema>
  required?: string[]
  minimum?: number
  minLength?: number
  maxLength?: number
  items?: FieldSchema
}
export type Values = Record<string, unknown>
export type Connection = { plugin: string; name: string; bots: string[] }
