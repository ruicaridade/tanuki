import { CardSkeleton } from '@/ui/Loading'
import { Input } from '@/components/ui/input'
import { useState } from 'react'
import { Search, ArrowLeft, MessagesSquare } from 'lucide-react'
import { botPath, dateTime, usePages, label, type Bot } from '@/api'
import type { Memory } from './api'
import { Button } from '@/components/ui/button'
import { Notice } from '@/ui/Notice'

export const MemoryPanel = ({ bot }: { bot: Bot }) => {
  const [search, setSearch] = useState('')
  const [conversation, setConversation] = useState('')
  const messages = usePages<Memory>(
    'memory',
    '/plugins/memory' +
      botPath(bot) +
      '/messages?' +
      new URLSearchParams(conversation ? { conversation } : { search }),
    30,
    true,
  )
  const rows = messages.data?.pages.flat() ?? []
  return (
    <div className="grid gap-4">
      <div>
        <h3 className="font-semibold">Memory</h3>
        <p className="mt-1 text-muted-foreground">
          Public messages and your private Tanuki chats, newest first.
        </p>
      </div>
      {conversation ? (
        <Button variant="outline" onClick={() => setConversation('')}>
          <ArrowLeft />
          Back to memories
        </Button>
      ) : (
        <form
          className="flex gap-2"
          onSubmit={(e) => {
            e.preventDefault()
            setSearch(String(new FormData(e.currentTarget).get('query')).trim())
          }}
        >
          <Input
            type="search"
            name="query"
            aria-label="Search memories"
            placeholder="Find a message…"
            maxLength={500}
            defaultValue={search}
            onChange={(e) => {
              if (!e.target.value) {
                setSearch('')
              }
            }}
          />
          <Button>
            <Search />
            Search
          </Button>
        </form>
      )}

      {messages.error ? (
        <Notice error={messages.error} />
      ) : messages.isPending ? (
        <CardSkeleton label="memories" />
      ) : (
        !rows.length && (
          <Notice>
            <MessagesSquare /> {search ? 'No matching messages.' : 'No messages yet.'}
            <Button size="sm" variant="outline" onClick={() => void messages.refetch()}>
              Refresh
            </Button>
          </Notice>
        )
      )}
      {rows.map((row) => (
        <article key={row.id} className="grid gap-2 rounded-xl border bg-card p-4">
          <div className="flex items-center gap-2 text-xs text-muted-foreground">
            <strong className="font-semibold text-foreground">{label(row.role)}</strong>
            {dateTime(row.occurred_at)}
            {!conversation && (
              <Button
                size="sm"
                variant="link"
                className="ml-auto"
                onClick={() => setConversation(row.conversation_id)}
              >
                Open thread
              </Button>
            )}
          </div>
          <p className="whitespace-pre-wrap wrap-anywhere leading-relaxed">{row.text}</p>
        </article>
      ))}
      {messages.hasNextPage && (
        <Button
          variant="secondary"
          disabled={messages.isFetching}
          onClick={() => void messages.fetchNextPage()}
        >
          Older messages
        </Button>
      )}
    </div>
  )
}
