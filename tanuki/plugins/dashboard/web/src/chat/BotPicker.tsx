import { DirectoryBack } from '@/ui/Directory'
import { SearchInput } from '@/ui/SearchInput'
import { useState } from 'react'
import { ArrowLeft, ArrowUpRight, LockKeyhole } from 'lucide-react'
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
    <div className="mx-auto w-full max-w-[56rem] px-5 py-4 @lg:px-10 @lg:py-12 @3xl:py-18">
      <DirectoryBack href={href('chat')}>
        <ArrowLeft size={16} />
        Threads
      </DirectoryBack>
      <div className="mb-6 grid items-center gap-5 @xl:grid-cols-[1fr_14rem]">
        <div>
          <h2 className="text-2xl @lg:text-3xl">Start a thread</h2>
          <p className="mt-2 flex items-center gap-1.5 text-muted-foreground">
            <LockKeyhole className="size-3.5" />
            Only you can see your threads.
          </p>
        </div>
        <SearchInput
          aria-label="Search available bots"
          placeholder="Find a bot…"
          value={search}
          onChange={(event) => setSearch(event.target.value)}
        />
      </div>
      <div className="grid gap-3 @sm:grid-cols-2 @2xl:grid-cols-3 @lg:gap-4">
        {bots.map((bot) => (
          <a
            className="group relative grid grid-cols-[auto_minmax(0,1fr)] items-center gap-4 rounded-2xl border bg-card p-4 shadow-xs transition-colors hover:border-primary/50 hover:bg-sidebar @sm:flex @sm:flex-col @sm:items-start @sm:p-5"
            href={href('chat', bot.name)}
            key={bot.id}
          >
            <div className="motion-safe:transition-transform motion-safe:group-hover:-rotate-6">
              <Portrait bot={bot} size={56} />
            </div>
            <div className="min-w-0 max-w-full">
              <h3 className="truncate pr-5 text-base font-semibold tracking-tight">
                {bot.display_name}
              </h3>
              <p className="mt-1 line-clamp-3 text-sm leading-relaxed wrap-anywhere text-muted-foreground">
                {bot.description}
              </p>
            </div>
            <ArrowUpRight
              className="absolute top-4 right-4 size-4 text-muted-foreground group-hover:text-primary"
              aria-hidden
            />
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
