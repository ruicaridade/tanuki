import { queryOptions } from '@tanstack/react-query'
import { request } from '@/api'
import { joinedThreadsKey, type ThreadSummary } from '@/teams/threads'
import { ThreadStatus, type Thread } from './threads'

const settledAfter = 48 * 60 * 60 * 1000
const prefix = '@'

export type TeamRowItem = ThreadSummary & Pick<Thread, 'status' | 'awaiting_approval' | 'archived'>

export const teamItem = (team: string) => prefix + team
export const teamOf = (item?: string) =>
  item?.startsWith(prefix) ? item.slice(prefix.length) : undefined

export const teamThreadList = queryOptions({
  queryKey: joinedThreadsKey,
  queryFn: () => request<ThreadSummary[]>('/team-threads'),
  refetchInterval: (query) => (query.state.data?.some((thread) => thread.working) ? 2500 : 60000),
  staleTime: 0,
  select: (threads): TeamRowItem[] =>
    threads.map((thread) => ({
      ...thread,
      status: thread.working ? ThreadStatus.Working : ThreadStatus.Idle,
      awaiting_approval: false,
      archived: !thread.working && Date.now() - Date.parse(thread.updated_at) > settledAfter,
    })),
})

type Filter = { settled: boolean; term: string; complete: boolean }
export const mergeRows = (
  threads: Thread[],
  teamThreads: TeamRowItem[],
  { settled, term, complete }: Filter,
) => {
  const oldest = threads.at(-1)
  const wanted = teamThreads.filter(
    (thread) =>
      thread.archived === settled &&
      `${thread.title} ${thread.team}`.toLowerCase().includes(term.toLowerCase()) &&
      (complete || !oldest || Date.parse(thread.updated_at) >= Date.parse(oldest.updated_at)),
  )
  const rows = [
    ...threads.map((thread) => ({ at: Date.parse(thread.updated_at), thread })),
    ...wanted.map((teamThread) => ({ at: Date.parse(teamThread.updated_at), teamThread })),
  ]
  return rows.sort((a, b) => b.at - a.at)
}
