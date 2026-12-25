import { CircleAlert, CircleCheck, CircleDashed, MessageCircleQuestion } from 'lucide-react'
import { dateTime, timeAgo } from '@/api'
import { cn } from '@/lib/utils'
import { canAcknowledge, ThreadStatus, type Thread } from './threads'

const states = {
  [ThreadStatus.Working]: { icon: CircleDashed, label: 'Working', color: 'text-chart-3' },
  [ThreadStatus.NeedsInput]: {
    icon: MessageCircleQuestion,
    label: 'Needs input',
    color: 'text-chart-1',
  },
  [ThreadStatus.Done]: { icon: CircleCheck, label: 'Done', color: 'text-success' },
  [ThreadStatus.Failed]: { icon: CircleAlert, label: 'Failed', color: 'text-destructive' },
}

type Props = {
  thread: Pick<Thread, 'status' | 'awaiting_approval' | 'archived' | 'updated_at'>
  onAcknowledge?: () => void
}

export const ThreadState = ({ thread, onAcknowledge }: Props) => {
  if (onAcknowledge && thread.archived) {
    return <span>Settled</span>
  }
  const status = thread.awaiting_approval ? ThreadStatus.NeedsInput : thread.status
  const age = timeAgo(thread.updated_at).replace('Just now', 'now').replace(' ago', '')
  const time = (
    <time className="tabular-nums" dateTime={thread.updated_at} title={dateTime(thread.updated_at)}>
      {age}
    </time>
  )
  if (status === ThreadStatus.Idle) {
    return onAcknowledge ? null : time
  }
  const { icon: Icon, label, color } = states[status]
  const badge = (
    <span className={cn('flex shrink-0 items-center gap-1 whitespace-nowrap font-medium', color)}>
      <Icon
        aria-hidden
        className={cn('size-3.5', status === ThreadStatus.Working && 'motion-safe:animate-spin')}
      />
      {label}
      {status === ThreadStatus.Working && time}
    </span>
  )
  if (onAcknowledge && canAcknowledge(thread)) {
    return (
      <button className="rounded hover:underline" title="Mark as read" onClick={onAcknowledge}>
        {badge}
      </button>
    )
  }
  return badge
}
