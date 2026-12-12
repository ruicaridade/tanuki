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
  <details className="activity-row">
    <summary>
      <Portrait bot={bot} size={36} />
      <span className="activity-name">
        <strong>{bot.display_name}</strong>
        <span title={event}>{names[event] ?? label(event)}</span>
      </span>
      {status}
      {stats}
      <time dateTime={at}>{dateTime(at)}</time>
      <ChevronRight className="activity-toggle" size={16} aria-hidden />
    </summary>
    <div className="activity-detail">{children}</div>
  </details>
)
