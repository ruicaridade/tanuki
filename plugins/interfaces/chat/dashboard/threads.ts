import { infiniteQueryOptions } from '@tanstack/react-query'
import { base, botPath, request, type Bot } from '@/api'

export enum ThreadStatus {
  Working = 'working',
  NeedsInput = 'needs_input',
  Done = 'done',
  Failed = 'failed',
  Idle = 'idle',
}

export type Thread = {
  status: ThreadStatus
  awaiting_approval: boolean
  id: string
  bot_id: string
  title: string
  archived: boolean
  last_message_id: string
  updated_at: string
}
export const canAcknowledge = (thread: Pick<Thread, 'status'>) =>
  thread.status === ThreadStatus.Done || thread.status === ThreadStatus.Failed

export type ActivityEntry =
  | { type: 'text'; id: number; text: string }
  | {
      type: 'tool'
      id: number
      tool: string
      detail: string | null
      status: 'running' | 'done' | 'failed'
    }

export type Message = {
  id: string
  occurred_at: string
  text: string
  outcome: string | null
  reply: string | null
  stopped: boolean
  activity: ActivityEntry[] | null
}
export type WaitingApproval = {
  bot: string
  bot_display_name: string
  request_id: string
  approval: {
    id: string
    tool: string
    arguments: string
    expires_at: string
    may_allow: boolean
  } | null
}
export type History = { thread: Thread; messages: Message[]; approvals: WaitingApproval[] }
export const threadPath = (bot: Bot) => base + botPath(bot) + '/threads'
export const threadKeys = {
  all: ['threads'] as const,
  settledCount: (userId: string) => ['threads', userId, 'settled-count'] as const,
  list: (userId: string, params: string) => ['threads', userId, params] as const,
  messages: (userId: string, botId: string, id?: string) => ['thread', userId, botId, id] as const,
}
export const pageSize = 40

export const threadList = (userId: string, search = '', archived = false) => {
  const params = new URLSearchParams({ search, archived: String(archived) }).toString()
  return infiniteQueryOptions({
    queryKey: threadKeys.list(userId, params),
    queryFn: ({ pageParam }) =>
      request<Thread[]>(base + '/threads?' + params + (pageParam ? '&before=' + pageParam : '')),
    refetchInterval: (query) =>
      query.state.data?.pages.some((page) =>
        page.some((thread) => thread.status === ThreadStatus.Working),
      )
        ? 2500
        : 60000,
    staleTime: 0,
    initialPageParam: '',
    getNextPageParam: (page) => (page.length === pageSize ? page.at(-1)?.last_message_id : undefined),
  })
}
