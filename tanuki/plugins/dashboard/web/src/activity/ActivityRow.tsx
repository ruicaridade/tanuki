import { cn } from '@/lib/utils'
import { chevronLayout, identityLayout, rowLayout, timeLayout } from './layout'
import { ChevronRight } from 'lucide-react'
import type { ReactNode } from 'react'
import { dateTime, label, type Bot } from '../api'
import { Portrait } from '../ui/Portrait'
type Props = {
  bot: Bot
  event: string
  at: string
  status?: ReactNode
  stats?: ReactNode
  children: ReactNode
}
const names: Record<string, string> = {
  'api.message.received': 'API message',
  'schedules.trigger.fired': 'Scheduled run',
  'dashboard.step.requested': 'Workflow step',
  'slack.message.received': 'Slack message',
}
export const ActivityRow = ({ bot, event, at, status, stats, children }: Props) => (
  <details className="group/row @container first:rounded-t-xl last:rounded-b-xl">
    <summary
      className={cn(
        rowLayout,
        'rounded-[inherit] transition-colors hover:bg-muted/60 group-open/row:bg-muted/60 [&::-webkit-details-marker]:hidden',
      )}
    >
      <Portrait bot={bot} size={36} />
      <span data-event-only={!status} className={identityLayout}>
        <strong className="text-sm font-semibold text-foreground">{bot.display_name}</strong>
        <span title={event}>{names[event] ?? label(event)}</span>
      </span>
      {status}
      {stats}
      <time data-event-only={!status} className={timeLayout} dateTime={at}>
        {dateTime(at)}
      </time>
      <ChevronRight
        className={cn(chevronLayout, 'transition-transform group-open/row:rotate-90')}
        size={16}
        aria-hidden
      />
    </summary>
    <div className="border-t bg-sidebar/50 p-4 @xl:px-6 @xl:pl-17">{children}</div>
  </details>
)
