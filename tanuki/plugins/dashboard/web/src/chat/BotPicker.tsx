import { useState } from 'react'
import { ArrowLeft, ArrowUpRight, Search } from 'lucide-react'
import type { Workspace } from '../api'
import { href } from '../navigation'
import { Portrait } from '../ui/Portrait'
import { Notice } from '../ui/Notice'
export const BotPicker = ({ workspace }: { workspace: Workspace }) => {
  const [search, setSearch] = useState('')
  const bots = workspace.bots.filter((bot) =>
    [bot.display_name, bot.name, bot.description]
      .join(' ')
      .toLowerCase()
      .includes(search.trim().toLowerCase()),
  )
  return (
    <div className="picker">
      <a href={href('chat')} className="directory-back">
        <ArrowLeft size={16} />
        Threads
      </a>
      <h2>Start a thread</h2>
      <p className="subtitle">Choose a bot to chat with.</p>
      <div className="search">
        <Search size={16} />
        <input
          aria-label="Search available bots"
          type="search"
          placeholder="Search bots…"
          value={search}
          onChange={(event) => setSearch(event.target.value)}
        />
      </div>
      <div className="grid gap-2">
        {bots.map((bot) => (
          <a className="directory-item" href={href('chat', bot.name)} key={bot.id}>
            <Portrait bot={bot} size={46} />
            <div className="flex-1 min-w-0">
              <strong>{bot.display_name}</strong>
              <p>{bot.description}</p>
            </div>
            <ArrowUpRight size={17} aria-hidden />
          </a>
        ))}
      </div>
      {!bots.length && (
        <Notice>
          {workspace.bots.length ? (
            'No matching bots.'
          ) : (
            <a href={href('bots', 'new', 'create')}>Create your first bot</a>
          )}
        </Notice>
      )}
    </div>
  )
}
