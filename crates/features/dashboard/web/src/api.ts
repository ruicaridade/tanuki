import { infiniteQueryOptions, QueryClient, queryOptions, useInfiniteQuery } from '@tanstack/react-query'

import { identities } from './extensions/identities'
import { Level, type Bot, type Workspace } from '../sdk/models'
export { Level, type Avatar, type Bot, type Workspace } from '../sdk/models'
export const base = '/plugins/dashboard'
const direct = [base + '/', location.origin + '/']
const address = (url: string) =>
  direct.some((prefix) => url.startsWith(prefix)) ? url : base + '/api' + url
export const botPath = (bot: Pick<Bot, 'name'>) => '/bots/' + encodeURIComponent(bot.name)
export const editable = (bot: Bot) => bot.level !== Level.Use
export const label = (name: string) =>
  identities[name]?.title ?? name.replaceAll(/[._]/g, ' ').replace(/^./, (c) => c.toUpperCase())
export const findModel = (workspace: Workspace, id: string | null) =>
  workspace.models.find((item) => item.id === (id ?? workspace.default_model))
export const modelName = (workspace: Workspace, bot: Bot) =>
  findModel(workspace, bot.model_id)?.name ?? bot.model_id ?? 'No model'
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
  const response = await fetch(address(url), {
    method,
    cache: 'no-store',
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
export type SavedProfile = { name: string; soul: string; updated_at: string }
export const keys = {
  workspace: ['workspace'],
  profile: (name: string) => ['profile', name],
  skillDraft: (botId: string) => ['skillDraft', botId],
  skills: (botId: string) => ['skills', botId],
}
export const profileQuery = (name: string) =>
  queryOptions({
    queryKey: keys.profile(name),
    queryFn: () => request<SavedProfile>(botPath({ name })),
  })
export const pagesQuery = <T extends { id: string }>(
  key: string,
  url: string,
  count = 40,
  live = false,
) =>
  infiniteQueryOptions({
    queryKey: [key, url],
    initialPageParam: '',
    queryFn: ({ pageParam }) =>
      request<T[]>(url + (pageParam ? (url.includes('?') ? '&' : '?') + 'before=' + pageParam : '')),
    getNextPageParam: (page) => (page.length === count ? page.at(-1)?.id : undefined),
    refetchInterval: live ? (query) => (query.state.dataUpdateCount === 1 ? 2000 : 12000) : false,
  })
export const usePages = <T extends { id: string }>(
  key: string,
  url: string,
  count?: number,
  live?: boolean,
  enabled = true,
) => useInfiniteQuery({ ...pagesQuery<T>(key, url, count, live), enabled })
