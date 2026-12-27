import type { ReactNode } from 'react'
import { href } from '@/navigation'
import { PageActions, PageCrumb } from '@/ui/PageHeader'
import { Portrait } from '@/ui/Portrait'
import type { Place } from './threads'

type Props = {
  place: Pick<Place, 'bot' | 'team'>
  status?: string
  children?: ReactNode
}

export const ThreadHeader = ({ place: { bot, team }, status, children }: Props) => {
  const name = team?.name ?? bot.display_name
  return (
    <>
      <PageCrumb>
        <Portrait bot={bot} size={20} />
        <h1 className="min-w-0 truncate">
          <a
            className="hover:underline"
            title={name + ' settings'}
            href={team ? href('teams', team.name) : href('bots', bot.name)}
          >
            {name}
          </a>
        </h1>
        <span
          aria-live="polite"
          className="truncate text-sm font-normal text-muted-foreground max-sm:hidden"
        >
          {status}
        </span>
      </PageCrumb>
      <PageActions>{children}</PageActions>
    </>
  )
}
