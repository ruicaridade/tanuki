import { DirectoryBack, DirectoryItem } from '@/ui/Directory'
import { SearchInput } from '@/ui/SearchInput'
import { useState } from 'react'
import { ArrowLeft, ArrowUpRight } from 'lucide-react'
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
    <div className="mx-auto w-full max-w-2xl p-5 @lg:p-10">
      <DirectoryBack href={href('chat')}>
        <ArrowLeft size={16} />
        Threads
      </DirectoryBack>
      <h2 className="text-2xl">Start a thread</h2>
      <p className="mt-2 mb-6 leading-relaxed text-muted-foreground">Choose a bot to chat with.</p>
      <SearchInput
        className="mb-4"
        aria-label="Search available bots"

        placeholder="Search bots…"
        value={search}
        onChange={(event) => setSearch(event.target.value)}
      />
      <div className="grid gap-2">
        {bots.map((bot) => (
          <DirectoryItem
            className="border-border bg-card p-4 hover:border-ring hover:bg-accent"
            href={href('chat', bot.name)}
            key={bot.id}
          >
            <Portrait bot={bot} size={46} />
            <div className="flex-1 min-w-0">
              <strong>{bot.display_name}</strong>
              <p className="mt-1 line-clamp-2 wrap-anywhere text-sm text-muted-foreground">
                {bot.description}
              </p>
            </div>
            <ArrowUpRight size={17} aria-hidden />
          </DirectoryItem>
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
