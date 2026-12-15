import { QueryClient, useInfiniteQuery } from '@tanstack/react-query'

import { identities } from './extensions/identities'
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
export type Bot = {
  id: string
  name: string
  display_name: string
  description: string
  level: Level
  builtin: boolean
  model_id: string
  config: { thinking: string; builtin_tools: string[] }
  avatar: Avatar
  portrait: string
  tools: string[]
  connections: string[]
}
export type Workspace = {
  logout_path: string | null
  user: { email: string; admin: boolean; id: string }
  bots: Bot[]
  models: { name: string; id: string }[]
  default_model: string
  tools: string[]
  plugins: string[]
}
export const base = '/plugins/dashboard'
export const botPath = (bot: Bot) => '/bots/' + encodeURIComponent(bot.name)
export const editable = (bot: Bot) => bot.level !== Level.Use
export const label = (name: string) =>
  identities[name]?.title ?? name.replaceAll(/[._]/g, ' ').replace(/^./, (c) => c.toUpperCase())
export const modelName = (workspace: Workspace, bot: Bot) =>
  workspace.models.find((item) => item.id === bot.model_id)?.name ?? bot.model_id
export const dateTime = (iso: string) =>
  new Date(iso).toLocaleString(undefined, {
    month: 'short',
    day: 'numeric',
    hour: 'numeric',
    minute: '2-digit',
  })
export const timeAgo = (iso: string) => {
  const seconds = (Date.now() - Date.parse(iso)) / 1000
  if (seconds < 60) {
    return 'Just now'
  }
  if (seconds < 3600) {
    return Math.floor(seconds / 60) + 'm ago'
  }
  if (seconds < 86400) {
    return Math.floor(seconds / 3600) + 'h ago'
  }
  if (seconds < 604800) {
    return Math.floor(seconds / 86400) + 'd ago'
  }
  return dateTime(iso)
}
export class ApiError extends Error {
  readonly status: number
  constructor(status: number, message: string) {
    super(message)
    this.status = status
  }
}
let token = ''
export const setToken = (value: string) => {
  token = value
}
export const hasToken = () => token.length > 0
export const client = new QueryClient({
  defaultOptions: {
    queries: { staleTime: 15000, retry: (count, error) => !(error instanceof ApiError) && count < 2 },
    mutations: { retry: false },
  },
})
client.setQueryDefaults(['skillDraft'], { gcTime: Infinity })

export const request = async <T>(url: string, method = 'GET', body?: unknown): Promise<T> => {
  const payload = body instanceof Blob ? body : body ? JSON.stringify(body) : undefined
  const response = await fetch(url, {
    method,
    cache: url === base + '/workspace' ? 'default' : 'no-store',
    signal: AbortSignal.timeout(20000),
    headers: {
      ...(token ? { Authorization: 'Bearer ' + token } : {}),
      ...(typeof payload === 'string' ? { 'Content-Type': 'application/json' } : {}),
    },
    body: payload,
  })
  if (!response.ok) {
    const data = await response.json().catch(() => null)
    const detail = data?.detail
    if (response.status === 401 && !url.startsWith(base + '/workspace')) {
      void client.invalidateQueries({ queryKey: keys.workspace })
    }
    throw new ApiError(
      response.status,
      typeof detail === 'string'
        ? detail
        : (detail?.[0]?.msg ?? 'Unable to complete that request. Please try again.'),
    )
  }
  if (response.status === 204) {
    return Promise.resolve<T>(undefined as T)
  }
  return response.json()
}
export const keys = {
  workspace: ['workspace'],
  profile: (name: string) => ['profile', name],
  skillDraft: (botId: string) => ['skillDraft', botId],
  skills: (botId: string) => ['skills', botId],
}
export const usePages = <T extends { id: string }>(
  key: string,
  url: string,
  count = 40,
  live = false,
  enabled = true,
) => {
  return useInfiniteQuery({
    enabled,
    queryKey: [key, url],
    initialPageParam: '',
    queryFn: ({ pageParam }) =>
      request<T[]>(url + (pageParam ? (url.includes('?') ? '&' : '?') + 'before=' + pageParam : '')),
    getNextPageParam: (page) => (page.length === count ? page.at(-1)?.id : undefined),
    refetchInterval: live ? (query) => (query.state.dataUpdateCount === 1 ? 2000 : 12000) : false,
  })
}
