import { infiniteQueryOptions } from '@tanstack/react-query'
import { base, botPath, request, type Bot } from '@/api'
import type { WaitingApproval } from '@/approvals'
import type { Team } from '@/teams/teams'

export enum ThreadStatus {
  Working = 'working',
  NeedsInput = 'needs_input',
  Done = 'done',
  Failed = 'failed',
  Idle = 'idle',
}

export type Audience = 'shared' | 'private'
export type Place = { bot: Bot; team?: Team; audience: Audience }

export type Thread = {
  id: string
  status: ThreadStatus
  session_id: string
  updated_at: string
}

export type ActivityEntry = {
  id: number
  tool: string
  detail: string | null
  status: 'running' | 'done' | 'failed'
}

export type Task = {
  id: string
  bot: string
  bot_display_name: string
  text: string
  status: 'queued' | 'running' | 'waiting' | 'completed' | 'failed' | 'skipped' | 'stopped'
  result: string | null
  awaiting_approval: boolean
}

export type Reply = { id: string; occurred_at: string; text: string }
export type Message = {
  id: string
  session_id: string
  user_id: string
  person: string | null
  occurred_at: string
  text: string
  outcome: string | null
  failure: string | null
  replies: Reply[]
  stopped: boolean
  answered_by: string | null
  activity: ActivityEntry[] | null
  tasks: Task[]
}
export type History = {
  thread: Thread | null
  messages: Message[]
  approvals: WaitingApproval[]
}
export type PreviousThread = {
  id: string
  title: string
  last_message_id: string | null
  updated_at: string
}

const pageSize = 40
const workingInterval = 1000
const sharedInterval = 5000
const privateInterval = 60000

export const placeKey = ({ bot, team, audience }: Place) =>
  [team ? 'team/' + team.name + '/' + bot.id : bot.id, audience].join('/')
export const threadPath = ({ bot, team, audience }: Place, action = '') =>
  base +
  botPath(bot) +
  '/thread' +
  action +
  '?' +
  new URLSearchParams({
    audience,
    ...(team && { team: team.name }),
  }).toString()

const historyOf = (queryKey: string[], url: string, idle: number | false) =>
  infiniteQueryOptions({
    queryKey,
    queryFn: ({ pageParam }) =>
      request<History>(url + (pageParam ? (url.includes('?') ? '&' : '?') + 'before=' + pageParam : '')),
    initialPageParam: '',
    getNextPageParam: (page) =>
      page.messages.length === pageSize ? page.messages.at(-1)?.id : undefined,
    refetchInterval: (query) =>
      idle && query.state.data?.pages.some((page) => page.messages.some((message) => !message.outcome))
        ? workingInterval
        : idle,
    staleTime: 0,
  })

export const threadHistory = (userId: string, place: Place) =>
  historyOf(
    ['thread', userId, placeKey(place)],
    threadPath(place),
    place.audience === 'shared' ? sharedInterval : privateInterval,
  )

const previousPath = (bot: Bot) => base + botPath(bot) + '/previous-threads'
export const previousHistory = (userId: string, bot: Bot, id: string) =>
  historyOf(
    ['thread', userId, bot.id, 'previous', id],
    previousPath(bot) + '/' + encodeURIComponent(id),
    false,
  )
export const previousThreads = (userId: string, bot: Bot) =>
  infiniteQueryOptions({
    queryKey: ['previous-threads', userId, bot.id],
    queryFn: ({ pageParam }) =>
      request<PreviousThread[]>(previousPath(bot) + (pageParam ? '?before=' + pageParam : '')),
    initialPageParam: '',
    getNextPageParam: (page) =>
      page.length === pageSize ? (page.at(-1)?.last_message_id ?? undefined) : undefined,
  })
