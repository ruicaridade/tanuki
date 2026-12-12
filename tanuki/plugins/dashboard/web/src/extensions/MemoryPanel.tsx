import { Input } from '@/components/ui/input'
import { useState } from 'react'
import { Search } from 'lucide-react'
import { botPath, dateTime, usePages, label, type Bot, type Memory } from '../api'
import { Button } from '@/components/ui/button'
import { Notice } from '../ui/Notice'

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
      {conversation ? (
        <Button variant="outline" onClick={() => setConversation('')}>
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
      <p className="text-muted-foreground text-xs">
        Public messages and your private Tanuki chats, newest first.
      </p>
      {messages.error ? (
        <Notice error={messages.error} />
      ) : messages.isPending ? (
        <Notice loading />
      ) : (
        !rows.length && (
          <Notice>
            No matching messages.
            <Button size="sm" variant="outline" onClick={() => void messages.refetch()}>
              Refresh
            </Button>
          </Notice>
        )
      )}
      {rows.map((row) => (
        <article key={row.id} className="border-t pt-3 grid gap-2">
          <div className="flex items-center gap-2 text-xs text-muted-foreground">
            <strong>{label(row.role)}</strong>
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
