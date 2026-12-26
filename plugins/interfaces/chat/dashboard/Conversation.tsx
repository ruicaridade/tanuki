import { MessagesSkeleton } from './MessagesSkeleton'
import { UserMessage } from './UserMessage'
import { Composer } from './Composer'
import { ThreadState } from './ThreadState'
import { useThreadPatch } from './useThreadPatch'
import { Input } from '@/components/ui/input'
import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import { useInfiniteQuery, useMutation } from '@tanstack/react-query'
import { Archive, ArchiveRestore, ArrowLeft, Check, Pencil, X } from 'lucide-react'
import { client, request, type Bot, type Workspace } from '@/api'
import { go, href } from '@/navigation'
import { DirectoryBack } from '@/ui/Directory'
import { Button } from '@/components/ui/button'
import { Notice } from '@/ui/Notice'
import { Character, characterStyle } from '@/ui/Character'
import { Portrait } from '@/ui/Portrait'
import { Approvals } from './Approvals'
import { Exchange } from './Exchange'
import { pageSize, threadKeys, threadPath, ThreadStatus, type Thread, type History } from './threads'

type Props = {
  bot: Bot
  workspace: Workspace
  threadId?: string
  draft: string
  onDraft: (text: string) => void
  onOpenInbox: () => void
}
export const Conversation = ({ bot, workspace, threadId, draft, onDraft, onOpenInbox }: Props) => {
  const [renaming, setRenaming] = useState(false)
  const transcript = useRef<HTMLDivElement>(null)
  const nearBottom = useRef(true)
  const column = useRef<HTMLDivElement>(null)
  const queryKey = threadKeys.messages(workspace.user.id, bot.id, threadId)
  const url = threadPath(bot)
  const endpoint = url + '/' + encodeURIComponent(threadId ?? '')
  const history = useInfiniteQuery({
    queryKey,
    enabled: !!threadId,
    queryFn: ({ pageParam }) => request<History>(endpoint + (pageParam ? '?before=' + pageParam : '')),
    initialPageParam: '',
    getNextPageParam: (page) =>
      page.messages.length === pageSize ? page.messages.at(-1)?.id : undefined,
    refetchInterval: (query) =>
      query.state.data?.pages[0]?.thread.status === ThreadStatus.Working ? 800 : 60000,
    staleTime: 0,
  })
  const thread = history.data?.pages[0]?.thread
  const approvals = history.data?.pages[0]?.approvals ?? []
  const latest = history.data?.pages[0]?.messages[0]
  const waiting = thread?.status === ThreadStatus.Working
  const messages = history.data?.pages.flatMap((page) => page.messages).reverse() ?? []
  const send = useMutation({
    mutationFn: ({ text }: { text: string; route: string }) =>
      request<Thread>(url, 'POST', { thread_id: threadId, text }),
    onSuccess: async (saved, { route }) => {
      nearBottom.current = true
      onDraft('')
      onOpenInbox()
      void client.invalidateQueries({ queryKey: threadKeys.all })
      void client.invalidateQueries({ queryKey: ['turns'] })
      if (!threadId && route === location.hash) {
        go('chat', bot.name, saved.id)
      }
      if (threadId) {
        await client.invalidateQueries({ queryKey })
      }
    },
  })
  const stop = useMutation({
    mutationFn: () => request<Thread>(endpoint + '/stop', 'POST'),
    onSettled: async () => {
      void client.invalidateQueries({ queryKey: threadKeys.all })
      await client.invalidateQueries({ queryKey })
    },
  })
  const patch = useThreadPatch(workspace.user.id)
  const toggleSettled = (thread: Thread) => {
    patch.mutate({ bot, thread, changes: { archived: !thread.archived } }, { onSuccess: onOpenInbox })
  }
  useLayoutEffect(() => {
    const viewport = transcript.current
    if (viewport && nearBottom.current) {
      viewport.scrollTop = viewport.scrollHeight
    }
  }, [latest?.id, latest?.outcome, send.isPending])
  const loading = !!threadId && history.isPending
  const fresh = !threadId && !send.isPending
  const perched = waiting || send.isPending || thread?.status === ThreadStatus.NeedsInput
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
  }, [loading, thread?.id])
  useEffect(() => {
    if (latest?.outcome) {
      void client.invalidateQueries({ queryKey: ['memory'] })
      void client.invalidateQueries({ queryKey: ['turns'] })
    }
  }, [latest?.id, latest?.outcome])
  useEffect(() => {
    if (
      thread?.status === ThreadStatus.Done ||
      thread?.status === ThreadStatus.NeedsInput ||
      thread?.status === ThreadStatus.Failed
    ) {
      void client.invalidateQueries({ queryKey: threadKeys.all })
    }
  }, [thread?.status])
  if (threadId && history.error) {
    return (
      <>
        <DirectoryBack className="m-4" href={href('chat')}>
          <ArrowLeft size={16} />
          Threads
        </DirectoryBack>
        <Notice error={history.error} retry={() => void history.refetch()} />
      </>
    )
  }
  return (
    <>
      <div
        aria-hidden
        data-visible={fresh}
        className="character-glow pointer-events-none absolute inset-0 opacity-0 transition-opacity duration-500 data-[visible=true]:opacity-100"
        style={characterStyle(bot.avatar)}
      />
      <header className="flex min-h-11 items-center gap-2 border-b px-3 py-1.5 @lg:gap-2.5 @lg:px-4">
        <DirectoryBack className="mb-0 py-2" aria-label="Back to threads" href={href('chat')}>
          <ArrowLeft size={18} />
        </DirectoryBack>
        <Portrait bot={bot} size={20} />
        {renaming && thread ? (
          <form
            className="flex-1 flex min-w-0 gap-1 items-center"
            onSubmit={(event) => {
              event.preventDefault()
              const title = String(new FormData(event.currentTarget).get('title')).trim()
              if (title) {
                patch.mutate(
                  { bot, thread, changes: { title } },
                  { onSuccess: () => setRenaming(false) },
                )
              }
            }}
          >
            <Input
              autoFocus
              name="title"
              aria-label="Thread title"
              required
              maxLength={100}
              defaultValue={thread.title}
              onFocus={(event) => event.currentTarget.select()}
              onKeyDown={(event) => {
                if (event.key === 'Escape') {
                  setRenaming(false)
                }
              }}
            />
            <Button size="icon-sm" disabled={patch.isPending} aria-label="Save title">
              <Check />
            </Button>
            <Button
              type="button"
              size="icon-sm"
              variant="ghost"
              aria-label="Cancel rename"
              onClick={() => setRenaming(false)}
            >
              <X />
            </Button>
          </form>
        ) : (
          <>
            <div className="flex min-w-0 flex-1 items-center gap-2.5 @max-lg:grid @max-lg:gap-0">
              <h2 className="truncate font-medium">
                {thread?.title ?? (loading ? 'Opening thread…' : 'New thread')}
              </h2>
              <div
                aria-live="polite"
                className="flex shrink-0 items-center gap-2.5 text-xs text-muted-foreground"
              >
                <a className="truncate hover:underline" href={href('bots', bot.name)}>
                  {bot.display_name}
                </a>
                {thread && (
                  <ThreadState
                    thread={thread}
                    onAcknowledge={() =>
                      patch.mutate({
                        bot,
                        thread,
                        changes: { acknowledge_message_id: thread.last_message_id },
                      })
                    }
                  />
                )}
              </div>
            </div>
            {thread && (
              <>
                <Button
                  size="icon-sm"
                  variant="ghost"
                  title="Rename thread"
                  aria-label="Rename thread"
                  onClick={() => setRenaming(true)}
                >
                  <Pencil />
                </Button>
                <Button
                  size="sm"
                  variant="ghost"
                  title={thread.archived ? 'Restore thread' : 'Settle thread'}
                  aria-label={thread.archived ? 'Restore thread' : 'Settle thread'}
                  disabled={patch.isPending || send.isPending || waiting}
                  onClick={() => toggleSettled(thread)}
                >
                  {thread.archived ? <ArchiveRestore /> : <Archive />}
                  <span className="hidden @md:inline">{thread.archived ? 'Restore' : 'Settle'}</span>
                </Button>
              </>
            )}
          </>
        )}
      </header>
      {patch.error && <Notice error={patch.error} />}
      <div
        className="min-h-0 flex-1 scroll-py-5 overflow-auto overscroll-contain px-4 @lg:px-8"
        ref={transcript}
        onScroll={(event) => {
          const view = event.currentTarget
          nearBottom.current = view.scrollHeight - view.scrollTop - view.clientHeight < 90
        }}
      >
        {loading ? (
          <MessagesSkeleton />
        ) : !thread && !send.isPending ? (
          <div className="mx-auto flex h-full min-h-40 max-w-md flex-col items-center justify-end pb-34 text-center">
            <h2 className="font-display text-3xl font-bold">{bot.display_name}</h2>
            <p className="mt-1 wrap-anywhere leading-relaxed text-muted-foreground">{bot.description}</p>
          </div>
        ) : (
          <div className="mx-auto max-w-[44rem]" ref={column} role="log" aria-label="Thread messages">
            {history.hasNextPage && (
              <Button
                className="block mx-auto"
                variant="ghost"
                size="sm"
                disabled={history.isFetching}
                onClick={async () => {
                  const view = transcript.current
                  const distance = view ? view.scrollHeight - view.scrollTop : 0
                  await history.fetchNextPage()
                  requestAnimationFrame(() => {
                    if (view) {
                      view.scrollTop = view.scrollHeight - distance
                    }
                  })
                }}
              >
                Load earlier messages
              </Button>
            )}
            {thread && !messages.length && <Notice>Earlier messages are no longer available.</Notice>}
            {messages.map((message) => (
              <Exchange
                key={message.id}
                message={message}
                bot={bot}
                awaitingApproval={thread?.awaiting_approval && message.id === latest?.id}
              />
            ))}
            {!!approvals.length && (
              <Approvals
                approvals={approvals}
                onSettled={() => void client.invalidateQueries({ queryKey })}
              />
            )}
            {send.isPending && <UserMessage>{send.variables.text}</UserMessage>}
          </div>
        )}
      </div>
      <div className="px-4 pt-4 pb-[max(1rem,env(safe-area-inset-bottom))] @lg:px-8 @lg:pb-6 [&>[role=alert]]:mx-auto [&>[role=alert]]:mb-2 [&>[role=alert]]:max-w-[44rem]">
        {send.error && <Notice error={send.error} />}
        {stop.error && <Notice error={stop.error} />}
        {thread?.archived ? (
          <Button
            variant="outline"
            className="flex mx-auto"
            disabled={patch.isPending}
            onClick={() => toggleSettled(thread)}
          >
            <ArchiveRestore />
            Restore to reply
          </Button>
        ) : (
          <div className="relative isolate">
            <div
              aria-hidden
              data-place={fresh ? 'stage' : perched ? 'perch' : 'hidden'}
              className="absolute bottom-full left-1/2 -z-10 -mb-3 -translate-x-1/2 transition-[left,translate,opacity] duration-500 ease-[cubic-bezier(0.3,1.4,0.5,1)] data-[place=hidden]:translate-y-full data-[place=hidden]:opacity-0 data-[place=perch]:left-[max(2.75rem,calc(50%-19rem))]"
            >
              <Character
                bot={bot}
                size={fresh ? 120 : 54}
                className={waiting ? 'animate-perch' : undefined}
              />
            </div>
            <Composer
              bot={bot}
              workspace={workspace}
              draft={draft}
              onDraft={onDraft}
              loading={loading}
              sending={send.isPending}
              waiting={waiting}
              stopping={stop.isPending}
              onStop={() => stop.mutate()}
              needsInput={thread?.status === ThreadStatus.NeedsInput}
              onSend={() => send.mutate({ text: draft.trim(), route: location.hash })}
            />
          </div>
        )}
      </div>
    </>
  )
}
