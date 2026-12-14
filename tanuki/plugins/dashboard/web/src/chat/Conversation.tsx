import { MessagesSkeleton } from './MessagesSkeleton'
import { UserMessage } from './UserMessage'
import { Textarea } from '@/components/ui/textarea'
import { Input } from '@/components/ui/input'
import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import { useInfiniteQuery, useMutation } from '@tanstack/react-query'
import { Archive, ArchiveRestore, ArrowLeft, ArrowUp, Check, Pencil, X } from 'lucide-react'
import { client, keys, request, type Bot } from '../api'
import { go, href } from '../navigation'
import { DirectoryBack } from '@/ui/Directory'
import { Button } from '@/components/ui/button'
import { Notice } from '../ui/Notice'
import { Portrait } from '../ui/Portrait'
import { Exchange } from './Exchange'
import { pageSize, threadKeys, threadPath, type Thread, type History } from './threads'

type Props = {
  bot: Bot
  userId: string
  threadId?: string
  draft: string
  onDraft: (text: string) => void
  onArchive: (archived: boolean) => void
}
export const Conversation = ({ bot, userId, threadId, draft, onDraft, onArchive }: Props) => {
  const [renaming, setRenaming] = useState(false)
  const editor = useRef<HTMLTextAreaElement>(null)
  const transcript = useRef<HTMLDivElement>(null)
  const nearBottom = useRef(true)
  const column = useRef<HTMLDivElement>(null)
  const queryKey = threadKeys.messages(userId, bot.id, threadId)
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
      query.state.data?.pages[0]?.messages.some((message) => !message.outcome) ? 1200 : false,
    staleTime: 0,
  })
  const thread = history.data?.pages[0]?.thread
  const latest = history.data?.pages[0]?.messages[0]
  const waiting = !!latest && !latest.outcome
  const messages = history.data?.pages.flatMap((page) => page.messages).reverse() ?? []
  const send = useMutation({
    mutationFn: ({ text }: { text: string; route: string }) =>
      request<Thread>(url, 'POST', { thread_id: threadId, text }),
    onSuccess: async (saved, { route }) => {
      nearBottom.current = true
      onDraft('')
      onArchive(false)
      void client.invalidateQueries({ queryKey: threadKeys.all })
      void client.invalidateQueries({ queryKey: keys.turns })
      if (!threadId && route === location.hash) {
        go('chat', bot.name, saved.id)
      }
      if (threadId) {
        await client.invalidateQueries({ queryKey })
      }
    },
  })
  const patch = useMutation({
    mutationFn: (changes: { title: string } | { archived: boolean }) =>
      request<Thread>(endpoint, 'PATCH', changes),
    onSuccess: async (saved, changes) => {
      setRenaming(false)
      if ('archived' in changes) {
        onArchive(false)
        if (saved.archived && location.hash === href('chat', bot.name, saved.id)) {
          go('chat')
        }
      }
      await Promise.all([
        client.invalidateQueries({ queryKey: threadKeys.all }),
        client.invalidateQueries({ queryKey }),
      ])
    },
  })
  useLayoutEffect(() => {
    const viewport = transcript.current
    if (viewport && nearBottom.current) {
      viewport.scrollTop = viewport.scrollHeight
    }
  }, [latest?.id, latest?.outcome, send.isPending])
  const busy = send.isPending || waiting
  const loading = !!threadId && history.isPending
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
      void client.invalidateQueries({ queryKey: keys.turns })
    }
  }, [latest?.id, latest?.outcome])
  useEffect(() => {
    if (!loading && matchMedia('(pointer: fine)').matches) {
      editor.current?.focus({ preventScroll: true })
    }
  }, [loading, send.isSuccess])
  const disabled = busy || loading || !draft.trim() || !!history.error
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
      <header className="flex items-center gap-2 border-b bg-card p-3 @lg:gap-3 @lg:px-7 @lg:py-5">
        <DirectoryBack className="mb-0 py-2" aria-label="Back to threads" href={href('chat')}>
          <ArrowLeft size={18} />
        </DirectoryBack>
        <Portrait bot={bot} size={38} />
        {renaming && thread ? (
          <form
            className="flex-1 flex min-w-0 gap-1 items-center"
            onSubmit={(event) => {
              event.preventDefault()
              const title = String(new FormData(event.currentTarget).get('title')).trim()
              if (title) {
                patch.mutate({ title })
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
            <div className="min-w-0 flex-1">
              <h2 className="truncate">
                {thread?.title ?? (loading ? 'Opening thread…' : 'New thread')}
              </h2>
              <a
                className="block text-xs truncate text-muted-foreground hover:underline"
                href={href('bots', bot.name)}
              >
                {bot.display_name} · @{bot.name}
              </a>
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
                  size="icon-sm"
                  variant="ghost"
                  title={thread.archived ? 'Restore thread' : 'Archive thread'}
                  aria-label={thread.archived ? 'Restore thread' : 'Archive thread'}
                  disabled={patch.isPending || send.isPending}
                  onClick={() => patch.mutate({ archived: !thread.archived })}
                >
                  {thread.archived ? <ArchiveRestore /> : <Archive />}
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
          <div className="mx-auto flex h-full min-h-60 max-w-md flex-col items-center justify-center text-center">
            <Portrait bot={bot} size={96} />
            <h2 className="mt-5 text-2xl @lg:text-3xl">{bot.display_name}</h2>
            <p className="mt-2 text-base wrap-anywhere leading-relaxed text-muted-foreground">
              {bot.description}
            </p>
          </div>
        ) : (
          <div className="mx-auto max-w-3xl" ref={column} role="log" aria-label="Thread messages">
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
              <Exchange key={message.id} message={message} bot={bot} />
            ))}
            {send.isPending && <UserMessage>{send.variables.text}</UserMessage>}
          </div>
        )}
      </div>
      <div className="px-4 pt-4 pb-[max(1rem,env(safe-area-inset-bottom))] @lg:px-8 @lg:pb-8 [&>[role=alert]]:mx-auto [&>[role=alert]]:mb-2 [&>[role=alert]]:max-w-3xl">
        {send.error && <Notice error={send.error} />}
        {thread?.archived ? (
          <Button
            variant="outline"
            className="flex mx-auto"
            disabled={patch.isPending}
            onClick={() => patch.mutate({ archived: false })}
          >
            <ArchiveRestore />
            Restore to reply
          </Button>
        ) : (
          <form
            className="mx-auto grid max-w-3xl gap-1 rounded-2xl border border-input bg-card p-3 shadow-md shadow-foreground/5 @lg:p-4 focus-within:border-ring focus-within:ring-2 focus-within:ring-ring/25"
            onSubmit={(event) => {
              event.preventDefault()
              if (!disabled) {
                send.mutate({ text: draft.trim(), route: location.hash })
              }
            }}
          >
            <Textarea
              className="field-sizing-content max-h-[26dvh] min-h-12 resize-none border-0 p-0 shadow-none focus-visible:ring-0 md:text-base dark:bg-transparent"
              ref={editor}
              rows={2}
              aria-label="Message"
              placeholder={'Message ' + bot.display_name + '…'}
              maxLength={50000}
              value={draft}
              readOnly={send.isPending}
              disabled={loading}
              onChange={(event) => onDraft(event.target.value)}
              onKeyDown={(event) => {
                if (event.key === 'Enter' && !event.shiftKey && !event.nativeEvent.isComposing) {
                  event.preventDefault()
                  event.currentTarget.form?.requestSubmit()
                }
              }}
            />
            <div className="flex items-center justify-between gap-3">
              <span
                className="text-xs text-muted-foreground pointer-coarse:data-[busy=false]:invisible"
                role="status"
                data-busy={busy}
              >
                {busy ? bot.display_name + ' is thinking…' : 'Shift + Enter for a new line'}
              </span>
              <Button className="rounded-full" size="icon" aria-label="Send message" disabled={disabled}>
                <ArrowUp />
              </Button>
            </div>
          </form>
        )}
      </div>
    </>
  )
}
