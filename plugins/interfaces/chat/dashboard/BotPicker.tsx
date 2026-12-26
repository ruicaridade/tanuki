import { DirectoryBack } from '@/ui/Directory'
import { SearchInput } from '@/ui/SearchInput'
import { useState } from 'react'
import { ArrowLeft, ArrowRight, LockKeyhole } from 'lucide-react'
import type { Workspace } from '@/api'
import { href } from '@/navigation'
import { Portrait } from '@/ui/Portrait'
import { Notice } from '@/ui/Notice'
import { SettingsCard, SettingsRow } from '@/ui/Settings'
export const BotPicker = ({ workspace }: { workspace: Workspace }) => {
  const [search, setSearch] = useState('')
  const bots = workspace.bots.filter((bot) =>
    [bot.display_name, bot.name, bot.description]
      .join(' ')
      .toLowerCase()
      .includes(search.trim().toLowerCase()),
  )
  return (
    <div className="mx-auto w-full max-w-3xl px-4 py-6 @lg:px-8 @lg:py-14">
      <DirectoryBack href={href('chat')}>
        <ArrowLeft size={16} />
        Threads
      </DirectoryBack>
      <div className="mb-6 grid items-center gap-5 @xl:grid-cols-[1fr_14rem]">
        <div>
          <h2 className="text-xl">Start a thread</h2>
          <p className="mt-0.5 flex items-center gap-1.5 text-muted-foreground">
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
      <SettingsCard className="overflow-hidden empty:hidden">
        {bots.map((bot) => (
          <a
            key={bot.id}
            href={href('chat', bot.name)}
            className="group transition-colors duration-75 hover:bg-muted/60 focus-visible:-outline-offset-2"
          >
            <SettingsRow
              icon={<Portrait bot={bot} size={32} />}
              title={bot.display_name}
              description={<span className="line-clamp-2">{bot.description}</span>}
            >
              <ArrowRight
                aria-hidden
                className="size-4 text-muted-foreground opacity-0 group-hover:opacity-100"
              />
            </SettingsRow>
          </a>
        ))}
      </SettingsCard>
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
