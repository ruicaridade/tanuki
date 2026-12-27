import { Fragment, useEffect, useLayoutEffect, useMemo, useRef, type ReactNode } from 'react'
import type { InfiniteData, UseInfiniteQueryResult } from '@tanstack/react-query'
import type { Bot, Workspace } from '@/api'
import { Button } from '@/components/ui/button'
import { Notice } from '@/ui/Notice'
import { BotReply } from './BotReply'
import { BotState } from './BotState'
import { FreshStart } from './FreshStart'
import { MessagesSkeleton } from './MessagesSkeleton'
import { PersonMessage } from './PersonMessage'
import { readTimeline } from './readTimeline'
import type { History } from './threads'

type Props = {
  bot: Bot
  workspace: Workspace
  history: UseInfiniteQueryResult<InfiniteData<History>>
  sending?: string
  empty?: ReactNode
  children?: ReactNode
}

export const Transcript = ({ bot, workspace, history, sending, empty, children }: Props) => {
  const transcript = useRef<HTMLDivElement>(null)
  const column = useRef<HTMLDivElement>(null)
  const nearBottom = useRef(true)
  const pages = history.data?.pages
  const messages = useMemo(() => pages?.flatMap((page) => page.messages).reverse() ?? [], [pages])
  const timeline = useMemo(() => readTimeline(messages), [messages])
  const latest = messages.at(-1)
  const thread = pages?.[0]?.thread
  const approvals = pages?.[0]?.approvals ?? []
  const filled = !!latest || sending !== undefined
  useLayoutEffect(() => {
    const view = transcript.current
    if (view && (nearBottom.current || sending !== undefined)) {
      view.scrollTop = view.scrollHeight
      nearBottom.current = true
    }
  }, [latest?.id, latest?.outcome, sending])
  useEffect(() => {
    const view = transcript.current
    if (!view) {
      return
    }
    const observer = new ResizeObserver(() => {
      if (nearBottom.current) {
        view.scrollTop = view.scrollHeight
      }
    })
    observer.observe(view)
    if (column.current) {
      observer.observe(column.current)
    }
    return () => observer.disconnect()
  }, [filled])
  const loadEarlier = async () => {
    const view = transcript.current
    const distance = view ? view.scrollHeight - view.scrollTop : 0
    await history.fetchNextPage()
    requestAnimationFrame(() => {
      if (view) {
        view.scrollTop = view.scrollHeight - distance
      }
    })
  }
  return (
    <div
      ref={transcript}
      className="min-h-0 flex-1 scroll-py-5 overflow-auto overscroll-contain px-4 @lg:px-8"
      onScroll={({ currentTarget: view }) => {
        nearBottom.current = view.scrollHeight - view.scrollTop - view.clientHeight < 90
      }}
    >
      {history.isPending ? (
        <MessagesSkeleton />
      ) : history.error && !pages ? (
        <div className="mx-auto max-w-[44rem] py-6">
          <Notice error={history.error} retry={() => void history.refetch()} />
        </div>
      ) : filled ? (
        <div className="mx-auto max-w-[44rem]" ref={column} role="log" aria-label="Messages">
          {history.hasNextPage && (
            <Button
              className="mx-auto mt-3 block"
              variant="ghost"
              size="sm"
              disabled={history.isFetchingNextPage}
              onClick={() => void loadEarlier()}
            >
              Load earlier messages
            </Button>
          )}
          {timeline.map((entry) => (
            <Fragment key={entry.id}>
              {entry.fresh && <FreshStart />}
              {entry.kind === 'person' ? (
                <PersonMessage
                  person={entry.message.person}
                  own={entry.message.user_id === workspace.user.id}
                  at={entry.at}
                >
                  {entry.message.text}
                </PersonMessage>
              ) : entry.kind === 'reply' ? (
                <BotReply bot={bot} workspace={workspace} reply={entry.reply} tasks={entry.tasks} />
              ) : (
                <BotState
                  bot={bot}
                  workspace={workspace}
                  message={entry.message}
                  awaitingApproval={!!approvals.length && !entry.message.outcome}
                />
              )}
            </Fragment>
          ))}
          {children}
          {thread && latest && thread.session_id !== latest.session_id && <FreshStart />}
          {sending !== undefined && (
            <PersonMessage own person={workspace.user.email}>
              {sending}
            </PersonMessage>
          )}
        </div>
      ) : (
        empty
      )}
    </div>
  )
}
