import { useEffect, useState } from 'react'
import { useInfiniteQuery } from '@tanstack/react-query'
import { Archive, ArrowLeft, MessageCircle, Search, SquarePen } from 'lucide-react'
import { base, request, timeAgo, type Workspace } from '../api'
import { href } from '../navigation'
import { Button } from '../ui/Button'
import { Notice } from '../ui/Notice'
import { Portrait } from '../ui/Portrait'
import { Conversation } from './Conversation'
import { BotPicker } from './BotPicker'
import { pageSize, threadKeys, type Thread } from './threads'
import './chat.css'
type Props = { workspace: Workspace; name?: string; threadId?: string }
export const Chat = ({ workspace, name, threadId }: Props) => {
  const [search, setSearch] = useState('')
  const [term, setTerm] = useState('')
  useEffect(() => {
    const delay = setTimeout(() => setTerm(search.trim()), 180)
    return () => clearTimeout(delay)
  }, [search])
  const [archived, setArchived] = useState(false)
  const [drafts, setDrafts] = useState<Record<string, string>>({})
  const params = new URLSearchParams({ search: term, archived: String(archived) }).toString()
  const threads = useInfiniteQuery({
    queryKey: threadKeys.list(workspace.user.id, params),
    queryFn: ({ pageParam }) =>
      request<Thread[]>(base + '/threads?' + params + (pageParam ? '&before=' + pageParam : '')),
    initialPageParam: '',
    getNextPageParam: (page) => (page.length === pageSize ? page.at(-1)?.last_message_id : undefined),
  })
  const rows = threads.data?.pages.flat() ?? []
  const active = workspace.bots.find((bot) => bot.name === name)
  const draftKey = threadId ?? active?.id ?? ''
  const newThread = href('chat', 'new', 'select')
  return (
    <div className={'split ' + (name ? 'show-detail' : '')}>
      <section className="directory" aria-label="Chat threads">
        <div className="directory-header">
          <div className="flex justify-between items-center gap-2">
            <h1>Chat</h1>
            <Button size="sm" asChild>
              <a href={newThread} onClick={() => setArchived(false)}>
                <SquarePen />
                New thread
              </a>
            </Button>
          </div>
          <div className="search">
            <Search size={16} />
            <input
              type="search"
              aria-label="Search threads"
              placeholder="Search threads…"
              maxLength={100}
              value={search}
              onChange={(event) => setSearch(event.target.value)}
            />
          </div>
          <div className="flex justify-between items-center">
            <h2 className="eyebrow ml-0! mb-0!">{archived ? 'Archived' : 'Recent'}</h2>
            <Button
              size="sm"
              variant="ghost"
              aria-pressed={archived}
              onClick={() => setArchived(!archived)}
            >
              {archived ? (
                <>
                  <ArrowLeft />
                  Recent
                </>
              ) : (
                <>
                  <Archive />
                  Archived
                </>
              )}
            </Button>
          </div>
        </div>
        <div className="directory-list">
          {threads.error ? (
            <Notice error={threads.error} retry={() => void threads.refetch()} />
          ) : threads.isPending ? (
            <Notice loading />
          ) : (
            rows.map((thread) => {
              const bot = workspace.bots.find((item) => item.id === thread.bot_id)
              return (
                bot && (
                  <a
                    key={thread.id}
                    className="directory-item"
                    href={href('chat', bot.name, thread.id)}
                    aria-current={thread.id === threadId ? 'page' : undefined}
                    title={thread.title}
                  >
                    <Portrait bot={bot} size={34} />
                    <div className="min-w-0 flex-1">
                      <strong>{thread.title}</strong>
                      <small>
                        {bot.display_name} · {timeAgo(thread.updated_at)}
                      </small>
                    </div>
                  </a>
                )
              )
            })
          )}
          {threads.isSuccess && !rows.length && (
            <Notice>
              <MessageCircle size={22} />
              {search
                ? 'No matching threads.'
                : archived
                  ? 'No archived threads.'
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
        </div>
      </section>
      <section className="detail chat-detail" aria-label="Conversation">
        {!name || threadId === 'select' ? (
          <BotPicker workspace={workspace} />
        ) : active ? (
          <Conversation
            key={draftKey}
            bot={active}
            userId={workspace.user.id}
            threadId={threadId}
            draft={drafts[draftKey] ?? ''}
            onDraft={(text) => setDrafts((current) => ({ ...current, [draftKey]: text }))}
            onArchive={setArchived}
          />
        ) : (
          <Notice>
            Bot unavailable.<a href={newThread}>Choose a bot</a>
          </Notice>
        )}
      </section>
    </div>
  )
}
