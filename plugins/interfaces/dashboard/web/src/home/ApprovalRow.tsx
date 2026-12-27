import { ChevronRight } from 'lucide-react'
import { cn } from '@/lib/utils'
import { label, type Bot } from '../api'
import type { Approval } from '../approvals'
import { ApprovalRequest } from '../ui/ApprovalRequest'
import { Portrait } from '../ui/Portrait'
import { rowLayout, RowMeta } from '../ui/Rows'

const valuesOf = (value: unknown): string[] =>
  value && typeof value === 'object'
    ? Object.values(value).flatMap(valuesOf)
    : value === null
      ? []
      : [String(value)]
const summarize = (text: string) => {
  try {
    return valuesOf(JSON.parse(text)).join(' · ')
  } catch {
    return text
  }
}
const timeOf = (iso: string) =>
  new Date(iso).toLocaleTimeString(undefined, { hour: 'numeric', minute: '2-digit' })

type Props = { bot?: Bot; name: string; displayName: string; approval: Approval }

export const ApprovalRow = ({ bot, name, displayName, approval }: Props) => (
  <details className="group/row px-0!">
    <summary
      className={cn(
        rowLayout,
        'cursor-pointer list-none rounded-lg px-3! transition-colors duration-75 hover:bg-muted/70 focus-visible:-outline-offset-2 [&::-webkit-details-marker]:hidden',
      )}
    >
      {bot && <Portrait bot={bot} size={24} />}
      <span className="max-w-1/3 shrink-0 truncate font-medium">{displayName}</span>
      <span className="max-w-1/2 shrink-0 truncate">{label(approval.tool)}</span>
      <span className="min-w-0 flex-1 truncate text-muted-foreground group-open/row:invisible">
        {summarize(approval.arguments)}
      </span>
      <RowMeta className="max-sm:hidden">Until {timeOf(approval.expires_at)}</RowMeta>
      <ChevronRight
        aria-hidden
        className="size-3.5 shrink-0 text-muted-foreground transition-transform group-open/row:rotate-90"
      />
    </summary>
    <div className="px-3 pt-2 pb-5 sm:pl-12">
      <ApprovalRequest bot={name} approval={approval} />
    </div>
  </details>
)
