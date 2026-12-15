import { useQuery } from '@tanstack/react-query'
import { base, botPath, client, keys, request, type Bot } from '../api'

import type { FieldSchema, Connection, Values } from '../../sdk/models'
export type { FieldSchema, Connection, Values } from '../../sdk/models'
export type Provider = {
  plugin: string
  description: string
  checkable: boolean
  credential_schema: FieldSchema
  settings_schema: FieldSchema
  bot_settings_schema: FieldSchema
}
export type Detail = Connection & { settings: Values; updated_at: string }
export type Assignment = { plugin: string; connection: string; settings: Values }
export const connections = base + '/connections'
export const connectionPath = ({ plugin, name }: Pick<Connection, 'plugin' | 'name'>) =>
  connections + '/' + encodeURIComponent(plugin) + '/' + encodeURIComponent(name)
export const assignments = (bot: Bot) => base + botPath(bot) + '/connections'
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
  await Promise.all([
    ...[managementKey, keys.workspace].map((queryKey) => client.invalidateQueries({ queryKey })),
    client.invalidateQueries({ predicate: (query) => query.meta?.dependsOnConnections === true }),
  ])
}
