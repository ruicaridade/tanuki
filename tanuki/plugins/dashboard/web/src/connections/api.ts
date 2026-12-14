import { useQuery } from '@tanstack/react-query'
import { base, botPath, client, keys, request, type Bot } from '../api'

export type FieldSchema = {
  title?: string
  type?: string
  format?: string
  description?: string
  default?: unknown
  enum?: string[]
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
export type Provider = {
  plugin: string
  description: string
  checkable: boolean
  credential_schema: FieldSchema
  settings_schema: FieldSchema
  bot_settings_schema: FieldSchema
}
export type Connection = { plugin: string; name: string; bots: string[] }
export type Detail = Connection & { settings: Values; updated_at: string }
export type Assignment = { plugin: string; connection: string; settings: Values }
export type SlackTeam = { team_id: string; created_at: string }
export type SlackApp = {
  team_id: string
  status: string
  install_url: string | null
  app_id: string | null
}

export const connections = base + '/connections'
export const connectionPath = ({ plugin, name }: Pick<Connection, 'plugin' | 'name'>) =>
  connections + '/' + encodeURIComponent(plugin) + '/' + encodeURIComponent(name)
export const assignments = (bot: Bot) => base + botPath(bot) + '/connections'
export const slackTeams = base + '/slack/workspaces'
export const slackApps = (bot: Bot) => base + '/slack' + botPath(bot) + '/apps'
export const managementKey = ['connections']
export const useResource = <T>(path: string, enabled = true) =>
  useQuery({
    queryKey: [...managementKey, path],
    enabled,
    queryFn: () => request<T>(path),
  })
export const useProviders = () => useResource<Provider[]>(connections + '/types')
export const useConnections = () => useResource<Connection[]>(connections)
export const refresh = async () => {
  await Promise.all(
    [managementKey, keys.workspace, keys.workflows].map((queryKey) =>
      client.invalidateQueries({ queryKey }),
    ),
  )
}
