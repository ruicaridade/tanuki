import { Lock } from 'lucide-react'
import { timeAgo, type Bot } from '../api'
import { Portrait } from '../ui/Portrait'
import { Row, RowMeta } from '../ui/Rows'
import type { Status } from './statuses'

export const StatusRow = ({ bot, status, href }: { bot: Bot; status: Status; href: string }) => (
  <Row href={href}>
    <Portrait bot={bot} size={24} />
    <span className="max-w-1/3 shrink-0 truncate font-medium">{bot.display_name}</span>
    <span className="min-w-0 flex-1 truncate text-muted-foreground" title={status.text}>
      {status.text}
    </span>
    {status.private && (
      <span title="Only you can see this" className="shrink-0 text-muted-foreground">
        <Lock aria-hidden className="size-3.5" />
        <span className="sr-only">Only you can see this</span>
      </span>
    )}
    <RowMeta>{timeAgo(status.updated_at)}</RowMeta>
  </Row>
)
