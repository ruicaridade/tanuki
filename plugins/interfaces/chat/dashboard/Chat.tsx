import { Suspense, useEffect, useState } from 'react'
import { useInfiniteQuery, useQuery } from '@tanstack/react-query'
import { Archive, ArrowLeft, ChevronRight, MessageCircle, SquarePen } from 'lucide-react'
import { base, request, type Workspace } from '@/api'
import { href } from '@/navigation'
import { Button } from '@/components/ui/button'
import { SplitView, Directory, DirectoryHeader, DirectoryList, Detail } from '@/ui/Directory'
import { ListSkeleton } from '@/ui/Loading'
import { Notice } from '@/ui/Notice'
import { SearchInput } from '@/ui/SearchInput'
import { conversation, teamConversation } from './conversations'
import { MessagesSkeleton } from './MessagesSkeleton'
import { BotPicker } from './BotPicker'
import { TeamRow } from './TeamRow'
import { teamOf } from './teamItem'
import { mergeRows, teamThreadList } from './teamThreads'
import { ThreadRow } from './ThreadRow'
import { threadKeys, threadList } from './threads'
import { useThreadPatch } from './useThreadPatch'

type Props = { workspace: Workspace; name?: string; threadId?: string }
export const Chat = ({ workspace, name, threadId }: Props) => {
  const [search, setSearch] = useState('')
  const [term, setTerm] = useState('')
  useEffect(() => {
    const delay = setTimeout(() => setTerm(search.trim()), 180)
    return () => clearTimeout(delay)
  }, [search])
  const [settled, setSettled] = useState(false)
  const [drafts, setDrafts] = useState<Record<string, string>>({})
  const threads = useInfiniteQuery(threadList(workspace.user.id, term, settled))
  const count = useQuery({
    queryKey: threadKeys.settledCount(workspace.user.id),
    queryFn: () => request<number>(base + '/threads/settled-count'),
    refetchInterval: 60000,
  })
  const patch = useThreadPatch(workspace.user.id)
  const teamThreads = useQuery(teamThreadList)
  const team = teamOf(name)
  const rows = mergeRows(threads.data?.pages.flat() ?? [], teamThreads.data ?? [], {
    settled,
    term,
    complete: !threads.hasNextPage,
  })
  const settledTeams = teamThreads.data?.filter((thread) => thread.archived).length ?? 0
  const active = workspace.bots.find((bot) => bot.name === name)
  const draftKey = threadId ?? active?.id ?? ''
  const newThread = href('chat', 'new', 'select')
  const openInbox = () => {
    setSettled(false)
    setSearch('')
    setTerm('')
  }
  return (
    <SplitView showDetail={Boolean(name)}>
      <Directory aria-label="Chat threads">
        <DirectoryHeader>
          <div className="flex justify-between items-center gap-2">
            <div className="flex items-center gap-1">
              {settled && (
                <Button
                  size="icon-sm"
                  variant="ghost"
                  aria-label="Back to chats"
                  onClick={() => setSettled(false)}
                >
                  <ArrowLeft />
                </Button>
              )}
              <h2 className="font-medium">{settled ? 'Settled' : 'Chats'}</h2>
            </div>
            <Button size="icon-sm" variant="ghost" title="New thread" asChild>
              <a href={newThread} aria-label="New thread" onClick={openInbox}>
                <SquarePen />
              </a>
            </Button>
          </div>
          <SearchInput
            aria-label="Search threads"
            placeholder={settled ? 'Search settled threads…' : 'Search threads…'}
            maxLength={100}
            value={search}
            onChange={(event) => setSearch(event.target.value)}
          />
        </DirectoryHeader>
        <DirectoryList
          key={String(settled)}
          className="min-h-0 flex-1 space-y-px overflow-y-auto overscroll-contain px-2 pt-1 pb-3"
        >
          {patch.error && <Notice error={patch.error} />}
          {threads.error ? (
            <Notice error={threads.error} retry={() => void threads.refetch()} />
          ) : threads.isPending ? (
            <ListSkeleton label="threads" avatarClassName="size-5 rounded-[28%]" />
          ) : (
            rows.map((row) => {
              if ('teamThread' in row) {
                const { teamThread } = row
                return (
                  <TeamRow
                    key={teamThread.id}
                    thread={teamThread}
                    selected={teamThread.id === threadId}
                  />
                )
              }
              const { thread } = row
              const bot = workspace.bots.find((item) => item.id === thread.bot_id)
              return (
                bot && (
                  <ThreadRow
                    key={thread.id}
                    thread={thread}
                    bot={bot}
                    selected={thread.id === threadId}
                    pending={patch.isPending && patch.variables.thread.id === thread.id}
                    onAcknowledge={() =>
                      patch.mutate({
                        bot,
                        thread,
                        changes: { acknowledge_message_id: thread.last_message_id },
                      })
                    }
                    onSettle={() =>
                      patch.mutate({ bot, thread, changes: { archived: !thread.archived } })
                    }
                  />
                )
              )
            })
          )}
          {threads.isSuccess && !rows.length && (
            <Notice>
              <MessageCircle size={22} />
              {search
                ? 'No matching threads.'
                : settled
                  ? 'No settled threads.'
                  : 'Start a thread to see it here.'}
            </Notice>
          )}
          {threads.hasNextPage && (
            <Button
              variant="ghost"
              className="w-full"
              disabled={threads.isFetching}
              onClick={() => void threads.fetchNextPage()}
            >
              Older threads
            </Button>
          )}
        </DirectoryList>
        {!settled && (
          <div className="border-t p-1.5">
            <Button
              variant="ghost"
              className="w-full justify-start rounded-lg"
              onClick={() => setSettled(true)}
            >
              <Archive />
              Settled
              <span className="ml-auto text-xs tabular-nums">
                {count.data === undefined ? undefined : count.data + settledTeams}
              </span>
              <ChevronRight />
            </Button>
          </div>
        )}
      </Directory>
      <Detail className="flex flex-col" aria-label="Conversation">
        <Suspense
          fallback={
            <div className="px-4 @lg:px-8">
              <MessagesSkeleton />
            </div>
          }
        >
          {!name || threadId === 'select' ? (
            <BotPicker workspace={workspace} />
          ) : team && threadId ? (
            <teamConversation.component
              key={threadId}
              workspace={workspace}
              name={team}
              threadId={threadId}
            />
          ) : active ? (
            <conversation.component
              key={draftKey}
              bot={active}
              workspace={workspace}
              threadId={threadId}
              draft={drafts[draftKey] ?? ''}
              onDraft={(text) => setDrafts((current) => ({ ...current, [draftKey]: text }))}
              onOpenInbox={openInbox}
            />
          ) : (
            <Notice>
              Bot unavailable.<a href={newThread}>Choose a bot</a>
            </Notice>
          )}
        </Suspense>
      </Detail>
    </SplitView>
  )
}
