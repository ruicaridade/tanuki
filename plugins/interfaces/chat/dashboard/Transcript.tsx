import { Fragment, useEffect, useLayoutEffect, useMemo, useRef, type ReactNode } from 'react'
import type { InfiniteData, UseInfiniteQueryResult } from '@tanstack/react-query'
import type { Bot, Workspace } from '@/api'
import { Button } from '@/components/ui/button'
import { Notice } from '@/ui/Notice'
import { Portrait } from '@/ui/Portrait'
import { BotReply } from './BotReply'
import { BotState } from './BotState'
import { Bubble } from './Bubble'
import { FreshStart } from './FreshStart'
import { MessagesSkeleton } from './MessagesSkeleton'
import { PersonMessage } from './PersonMessage'
import { findWorking, readTimeline } from './readTimeline'
import { TaskList } from './TaskList'
import { dayOf, isContinued } from './speakers'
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
  const tasks = findWorking(messages)?.tasks ?? []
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
        <div className="mx-auto max-w-[44rem] pb-2" ref={column} role="log" aria-label="Messages">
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
          {timeline.map((entry, index) => {
            const previous = timeline[index - 1]
            const position = {
              first: !isContinued(previous, entry),
              last: !isContinued(entry, timeline[index + 1]),
            }
            return (
              <Fragment key={entry.id}>
                {entry.fresh && <FreshStart />}
                {(!previous || dayOf(previous.at) !== dayOf(entry.at)) && (
                  <div className="mt-6 flex items-center gap-3 text-xs text-muted-foreground before:h-px before:flex-1 before:bg-border after:h-px after:flex-1 after:bg-border">
                    <span className="rounded-full bg-muted px-3 py-1">{dayOf(entry.at)}</span>
                  </div>
                )}
                {entry.kind === 'person' ? (
                  <PersonMessage
                    {...position}
                    person={entry.message.person}
                    own={entry.message.user_id === workspace.user.id}
                    at={entry.at}
                  >
                    {entry.message.text}
                  </PersonMessage>
                ) : entry.kind === 'reply' ? (
                  <BotReply
                    {...position}
                    bot={bot}
                    workspace={workspace}
                    reply={entry.reply}
                    tasks={entry.tasks}
                  />
                ) : (
                  <BotState {...position} bot={bot} workspace={workspace} message={entry.message} />
                )}
              </Fragment>
            )
          })}
          {!!tasks.length && (
            <Bubble first last name={bot.display_name} portrait={<Portrait bot={bot} size={28} />}>
              <TaskList tasks={tasks} workspace={workspace} />
            </Bubble>
          )}
          {children}
          {thread && latest && thread.session_id !== latest.session_id && <FreshStart />}
          {sending !== undefined && (
            <PersonMessage own first last person={workspace.user.email}>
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
