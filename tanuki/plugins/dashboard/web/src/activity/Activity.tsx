import { useState } from 'react'
import { RefreshCw, Search } from 'lucide-react'
import { client, label, type Workspace } from '../api'
import { href, go } from '../navigation'
import { Button } from '../ui/Button'
import { EventLog } from './EventLog'
import { Threads } from './Threads'
type Props = { workspace: Workspace; item?: string; filter?: string }
export type FeedProps = { workspace: Workspace; query: string; search: string }
export const Activity = ({ workspace, item, filter }: Props) => {
  const [search, setSearch] = useState('')
  const page = item === 'turns' || item === 'events' ? item : 'conversations'
  const query = filter ? '?bot_id=' + encodeURIComponent(filter) : ''
  const props = { workspace, query, search: search.trim().toLowerCase() }
  return (
    <>
      <div className="flex items-center gap-3 justify-between">
        <h1>Activity</h1>
        <Button variant="outline" size="sm" onClick={() => void client.invalidateQueries()}>
          <RefreshCw />
          Refresh
        </Button>
      </div>
      <p className="subtitle">
        Follow your bots across public conversations, your chats and scheduled runs.
      </p>
      <nav aria-label="Activity" className="tabs">
        {['conversations', 'turns', 'events'].map((tab) => (
          <a
            key={tab}
            aria-current={page === tab ? 'page' : undefined}
            href={href('activity', tab, filter ?? '')}
          >
            {label(tab)}
          </a>
        ))}
      </nav>
      <div className="toolbar">
        <div className="search">
          <Search size={17} />
          <input
            type="search"
            aria-label="Search loaded activity"
            placeholder="Search recent activity…"
            value={search}
            onChange={(e) => setSearch(e.target.value)}
          />
        </div>
        <select
          className="max-w-52"
          aria-label="Filter by bot"
          value={filter ?? ''}
          onChange={(e) => go('activity', page, e.target.value)}
        >
          <option value="">All bots</option>
          {workspace.bots.map((bot) => (
            <option key={bot.id} value={bot.id}>
              {bot.display_name}
            </option>
          ))}
        </select>
      </div>
      {page === 'events' ? (
        <EventLog {...props} />
      ) : (
        <Threads {...props} key={page + query} single={page === 'turns'} />
      )}
    </>
  )
}
