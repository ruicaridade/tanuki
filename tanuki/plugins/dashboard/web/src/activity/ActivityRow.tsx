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
  <details className="group/row @container">
    <summary className="grid grid-cols-[2.25rem_minmax(0,1fr)_auto_1rem] items-center gap-x-3 gap-y-2 p-4 text-xs text-muted-foreground transition-colors hover:bg-muted/60 group-open/row:bg-muted/60 @xl:grid-cols-[2.25rem_minmax(0,1fr)_auto_auto_1rem] @xl:px-6 @4xl:grid-cols-[2.25rem_minmax(0,1fr)_auto_auto_auto_1rem] @4xl:gap-x-5 [&::-webkit-details-marker]:hidden">
      <Portrait bot={bot} size={36} />
      <span className="grid gap-0.5 [&>*]:truncate">
        <strong className="text-sm font-medium text-foreground">{bot.display_name}</strong>
        <span title={event}>{names[event] ?? label(event)}</span>
      </span>
      {status}
      {stats}
      <time
        className="col-start-2 col-end-[-1] row-start-2 tabular-nums @xl:col-start-[-3] @xl:col-end-[-2] @xl:row-start-1 @xl:text-right"
        dateTime={at}
      >
        {dateTime(at)}
      </time>
      <ChevronRight
        className="col-start-[-2] row-start-1 transition-transform group-open/row:rotate-90"
        size={16}
        aria-hidden
      />
    </summary>
    <div className="p-4 @xl:px-6 @xl:pl-18">{children}</div>
  </details>
)
