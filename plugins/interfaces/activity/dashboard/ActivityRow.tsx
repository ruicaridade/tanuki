import type { ReactNode } from 'react'
import { ChevronRight } from 'lucide-react'
import { eventLabels } from '@/extensions/identities'
import { cn } from '@/lib/utils'
import { Portrait } from '@/ui/Portrait'
import { dateTime, label, type Bot } from './api'
import { chevronLayout, identityLayout, rowLayout, timeLayout } from './layout'

type Props = {
  bot: Bot
  event: string
  at: string
  summary?: ReactNode
  status?: ReactNode
  stats?: ReactNode
  children: ReactNode
}
const names: Record<string, string> = {
  'api.message.received': 'API message',
}
export const ActivityRow = ({ bot, event, at, summary, status, stats, children }: Props) => (
  <details className="group/row @container">
    <summary
      className={cn(
        rowLayout,
        'cursor-default transition-colors duration-75 hover:bg-muted/70 focus-visible:-outline-offset-2 group-open/row:bg-muted/70 [&::-webkit-details-marker]:hidden',
      )}
    >
      <Portrait bot={bot} size={24} />
      <span className={identityLayout}>
        {status}
        <strong className="max-w-1/2 shrink-0 truncate text-sm font-medium text-foreground">
          {bot.display_name}
        </strong>
        <span title={event} className="min-w-0 truncate text-sm">
          {eventLabels[event]?.label ?? names[event] ?? label(event)}
          {summary && <span className="max-sm:hidden"> · {summary}</span>}
        </span>
      </span>
      {stats}
      <time className={timeLayout} dateTime={at}>
        {dateTime(at)}
      </time>
      <ChevronRight
        className={cn(chevronLayout, 'size-3.5 transition-transform group-open/row:rotate-90')}
        aria-hidden
      />
    </summary>
    <div className="px-3 pt-3 pb-5 @xl:pl-12">{children}</div>
  </details>
)
