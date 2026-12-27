import { queryOptions } from '@tanstack/react-query'
import { client, request } from '../api'

export type LimitName = 'bots_per_person' | 'default_hourly_requests' | 'default_daily_usd' | 'daily_usd'
export type Limits = {
  bots_per_person: number
  default_hourly_requests: number
  default_daily_usd: string
  daily_usd: string | null
  locked: LimitName[]
}
export type LimitsPatch = Partial<Record<LimitName, number | string | null>>
export type PluginItem = { name: string; enabled: boolean; locked: boolean }
export type McpTool = {
  name: string
  description: string
  read_only: boolean
  [other: string]: unknown
}
export type McpServer = { name: string; url: string; tools: McpTool[]; locked: boolean }
export type SettingsDetail = {
  limits: Limits
  plugins: PluginItem[]
  mcp_servers: McpServer[]
  restart: 'current' | 'needed' | 'restarting'
  problems: string[]
}

export const settingsQuery = queryOptions({
  queryKey: ['settings'],
  queryFn: () => request<SettingsDetail>('/settings'),
})
export const saveSettings = async (path: string, method: string, body?: unknown) => {
  const saved = await request<SettingsDetail>('/settings' + path, method, body)
  client.setQueryData(settingsQuery.queryKey, saved)
}
export const serverPath = (name: string) => '/mcp-servers/' + encodeURIComponent(name)
