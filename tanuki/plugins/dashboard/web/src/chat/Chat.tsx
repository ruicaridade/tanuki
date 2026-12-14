import { ListSkeleton } from '@/ui/Loading'
import {
  SplitView,
  Directory,
  DirectoryHeader,
  DirectoryList,
  DirectoryItem,
  Detail,
} from '@/ui/Directory'
import { SearchInput } from '@/ui/SearchInput'
import { useEffect, useState } from 'react'
import { useInfiniteQuery } from '@tanstack/react-query'
import { Archive, Clock3, MessageCircle, SquarePen } from 'lucide-react'
import { timeAgo, type Workspace } from '../api'
import { href } from '../navigation'
import { Button } from '@/components/ui/button'
import { Notice } from '../ui/Notice'
import { Portrait } from '../ui/Portrait'
import { Conversation } from './Conversation'
import { BotPicker } from './BotPicker'
import { threadList } from './threads'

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
  const threads = useInfiniteQuery(threadList(workspace.user.id, term, archived))
  const rows = threads.data?.pages.flat() ?? []
  const active = workspace.bots.find((bot) => bot.name === name)
  const draftKey = threadId ?? active?.id ?? ''
  const newThread = href('chat', 'new', 'select')
  return (
    <SplitView showDetail={Boolean(name)}>
      <Directory aria-label="Chat threads">
        <DirectoryHeader>
          <div className="flex justify-between items-center gap-2">
            <h1>Chat</h1>
            <Button size="sm" asChild>
              <a href={newThread} onClick={() => setArchived(false)}>
                <SquarePen />
                New thread
              </a>
            </Button>
          </div>
          <SearchInput
            aria-label="Search threads"
            placeholder="Search threads…"
            maxLength={100}
            value={search}
            onChange={(event) => setSearch(event.target.value)}
          />
          <div
            className="flex items-center gap-1 rounded-lg border bg-muted p-0.5"
            role="group"
            aria-label="Thread list"
          >
            {[false, true].map((past) => (
              <Button
                key={String(past)}
                variant="ghost"
                size="sm"
                className="flex-1 text-muted-foreground aria-pressed:bg-card aria-pressed:text-foreground aria-pressed:shadow-xs"
                aria-pressed={archived === past}
                onClick={() => setArchived(past)}
              >
                {past ? <Archive /> : <Clock3 />}
                {past ? 'Archived' : 'Recent'}
              </Button>
            ))}
          </div>
        </DirectoryHeader>
        <DirectoryList>
          {threads.error ? (
            <Notice error={threads.error} retry={() => void threads.refetch()} />
          ) : threads.isPending ? (
            <ListSkeleton label="threads" avatarClassName="size-9.5 rounded-[28%]" />
          ) : (
            rows.map((thread) => {
              const bot = workspace.bots.find((item) => item.id === thread.bot_id)
              return (
                bot && (
                  <DirectoryItem
                    key={thread.id}
                    href={href('chat', bot.name, thread.id)}
                    aria-current={thread.id === threadId ? 'page' : undefined}
                    title={thread.title}
                  >
                    <Portrait bot={bot} size={38} />
                    <div className="min-w-0 flex-1">
                      <strong>{thread.title}</strong>
                      <small>
                        {bot.display_name} · {timeAgo(thread.updated_at)}
                      </small>
                    </div>
                  </DirectoryItem>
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
        </DirectoryList>
      </Directory>
      <Detail className="flex flex-col" aria-label="Conversation">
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
      </Detail>
    </SplitView>
  )
}
