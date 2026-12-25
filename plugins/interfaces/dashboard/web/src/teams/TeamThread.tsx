import { Fragment, useLayoutEffect, useRef, useState } from 'react'
import { useInfiniteQuery, useMutation } from '@tanstack/react-query'
import { ArrowLeft, ArrowUp } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Textarea } from '@/components/ui/textarea'
import { client, request, type Workspace } from '../api'
import { CardSkeleton } from '../ui/Loading'
import { Notice } from '../ui/Notice'
import type { Team } from './teams'
import { ThreadMessage, TypingMessage } from './ThreadMessage'
import {
  entriesPerPage,
  isActive,
  joinedThreadsKey,
  readMessages,
  readTyping,
  threadKey,
  threadsPath,
  untitled,
  type TeamThread as Thread,
} from './threads'

const dayOf = (iso: string) =>
  new Date(iso).toLocaleDateString(undefined, { weekday: 'long', month: 'long', day: 'numeric' })

type Props = { workspace: Workspace; team: Team; id: string; back: string; narrowOnly?: boolean }
export const TeamThread = ({ workspace, team, id, back, narrowOnly }: Props) => {
  const [draft, setDraft] = useState('')
  const editor = useRef<HTMLTextAreaElement>(null)
  const transcript = useRef<HTMLDivElement>(null)
  const nearBottom = useRef(true)
  const queryKey = threadKey(team, id)
  const path = threadsPath(team) + '/' + encodeURIComponent(id)
  const history = useInfiniteQuery({
    queryKey,
    queryFn: ({ pageParam }) => request<Thread>(path + (pageParam && '?before=' + pageParam)),
    initialPageParam: '',
    getNextPageParam: (page) =>
      page.entries.length === entriesPerPage ? page.entries.at(-1)?.id : undefined,
    refetchInterval: (query) => {
      const latest = query.state.data?.pages[0]
      return latest && isActive(latest) ? 2000 : 15000
    },
    staleTime: 0,
  })
  const thread = history.data?.pages[0]
  const entries = history.data?.pages.flatMap((page) => page.entries).reverse() ?? []
  const messages = readMessages(entries, workspace.user.email)
  const typing = readTyping(entries)
  const leader = thread?.reachable.find(({ bot }) => bot === thread.leader)
  const teammates = thread?.reachable.filter(({ bot }) => bot !== thread.leader) ?? []
  const send = useMutation({
    mutationFn: (text: string) => request(path + '/messages', 'POST', { text }),
    onSuccess: async () => {
      nearBottom.current = true
      setDraft('')
      void client.invalidateQueries({ queryKey: joinedThreadsKey })
      await client.invalidateQueries({ queryKey })
    },
  })
  const mention = (name: string) => {
    setDraft((draft && !/\s$/.test(draft) ? draft + ' ' : draft) + '@' + name + ' ')
    editor.current?.focus()
  }
  const newest = entries.at(-1)
  const progress = typing.map((bot) => bot.bot + bot.status).join()
  useLayoutEffect(() => {
    const view = transcript.current
    if (view && nearBottom.current) {
      view.scrollTop = view.scrollHeight
    }
  }, [newest?.id, progress])
  return (
    <div className="grid h-full grid-rows-[auto_minmax(0,1fr)_auto]">
      <header className="flex items-center gap-3 border-b p-3 @lg:px-6">
        <Button
          variant="ghost"
          size="icon-sm"
          className={narrowOnly ? 'min-[900px]:hidden' : undefined}
          asChild
        >
          <a href={back} aria-label="Back">
            <ArrowLeft />
          </a>
        </Button>
        <div className="min-w-0 flex-1">
          <h2 className="truncate text-sm @lg:text-base">
            {thread ? thread.title || untitled : 'Opening thread…'}
          </h2>
          <p className="truncate text-xs text-muted-foreground">
            {[team.name, ...(thread?.reachable.map((bot) => bot.display_name) ?? [])].join(' · ')}
          </p>
        </div>
      </header>
      <div
        ref={transcript}
        className="overflow-auto px-4 @lg:px-8"
        onScroll={({ currentTarget: view }) => {
          nearBottom.current = view.scrollHeight - view.scrollTop - view.clientHeight < 80
        }}
      >
        <div className="mx-auto grid max-w-3xl py-4">
          {history.isPending && <CardSkeleton label="thread" />}
          {history.error && <Notice error={history.error} retry={() => void history.refetch()} />}
          {history.hasNextPage && (
            <Button
              variant="outline"
              size="sm"
              className="justify-self-center"
              disabled={history.isFetchingNextPage}
              onClick={() => {
                nearBottom.current = false
                void history.fetchNextPage()
              }}
            >
              Show earlier
            </Button>
          )}
          {messages.map((message, index) => {
            const previous = messages[index - 1]
            const sameDay = !!previous && dayOf(previous.at) === dayOf(message.at)
            return (
              <Fragment key={message.id}>
                {!sameDay && (
                  <p className="mx-auto mt-4 w-fit rounded-full bg-muted px-3 py-1 text-xs text-muted-foreground">
                    {dayOf(message.at)}
                  </p>
                )}
                <ThreadMessage
                  message={message}
                  follows={sameDay && previous.author === message.author}
                  workspace={workspace}
                  team={team}
                />
              </Fragment>
            )
          })}
          {typing.map((bot) => (
            <TypingMessage key={bot.bot} typing={bot} workspace={workspace} team={team} />
          ))}
        </div>
      </div>
      {thread && (
        <form
          className="px-4 pt-4 pb-[max(1rem,env(safe-area-inset-bottom))] @lg:px-8 @lg:pb-8"
          onSubmit={(event) => {
            event.preventDefault()
            if (draft.trim() && !send.isPending) {
              send.mutate(draft.trim())
            }
          }}
        >
          <div className="mx-auto grid max-w-3xl gap-2">
            {send.error && <Notice error={send.error} />}
            <div className="grid gap-2 rounded-3xl border bg-card p-2.5 shadow-lg shadow-foreground/5 transition-colors focus-within:border-ring/50 dark:bg-muted">
              <Textarea
                ref={editor}
                rows={2}
                aria-label="Message"
                placeholder={
                  'Write to ' + (leader?.display_name ?? 'the leader') + ', or mention someone…'
                }
                className="field-sizing-content max-h-[30dvh] min-h-14 resize-none border-0 px-2.5 py-1.5 leading-relaxed shadow-none focus-visible:ring-0 md:text-base dark:bg-transparent"
                maxLength={50000}
                value={draft}
                readOnly={send.isPending}
                onChange={(event) => setDraft(event.target.value)}
                onKeyDown={(event) => {
                  if (event.key === 'Enter' && !event.shiftKey && !event.nativeEvent.isComposing) {
                    event.preventDefault()
                    event.currentTarget.form?.requestSubmit()
                  }
                }}
              />
              <div className="flex items-end gap-2">
                <div className="flex min-w-0 flex-1 flex-wrap gap-1">
                  {teammates.map((teammate) => (
                    <Button
                      key={teammate.bot}
                      type="button"
                      variant="ghost"
                      size="sm"
                      className="h-7 rounded-full px-2.5 text-xs text-muted-foreground"
                      title={'Mention ' + teammate.display_name}
                      onClick={() => mention(teammate.bot)}
                    >
                      @{teammate.bot}
                    </Button>
                  ))}
                </div>
                <Button
                  className="rounded-full disabled:bg-secondary disabled:text-muted-foreground"
                  size="icon"
                  aria-label="Send message"
                  title="Send message (Enter)"
                  disabled={!draft.trim() || send.isPending}
                >
                  <ArrowUp className="size-5" />
                </Button>
              </div>
            </div>
            <p className="px-2 text-xs text-muted-foreground">
              Once you write here, the bots do only what everyone in the thread has access to.
            </p>
          </div>
        </form>
      )}
    </div>
  )
}
