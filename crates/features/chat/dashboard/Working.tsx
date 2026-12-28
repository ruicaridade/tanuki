import { ChevronUp } from 'lucide-react'
import type { Bot } from '@/api'
import { Activity, labelOf } from './Activity'
import type { Message } from './threads'

type Props = { bot: Bot; message?: Message; awaitingApproval: boolean }

export const Working = ({ bot, message, awaitingApproval }: Props) => {
  const activity = message?.activity ?? []
  const current = activity.filter(({ status }) => status === 'running').at(-1)
  const phrase = awaitingApproval
    ? 'is waiting for approval'
    : activity.length || message?.replies.length
      ? 'is working…'
      : 'is thinking…'
  const line = message && (
    <>
      <span aria-live="polite" className="shrink-0">
        <strong className="font-semibold">{bot.display_name}</strong> {phrase}
      </span>
      {!awaitingApproval && current && (
        <span className="truncate opacity-80" title={current.detail ?? undefined}>
          {[labelOf(current.tool), current.detail].filter(Boolean).join(' · ')}
        </span>
      )}
    </>
  )
  return (
    <div className="mx-auto min-h-7 max-w-[44rem] px-4 text-xs text-muted-foreground">
      {activity.length ? (
        <details className="group/working flex flex-col-reverse">
          <summary className="flex min-h-7 cursor-pointer list-none items-center gap-2 hover:text-foreground [&::-webkit-details-marker]:hidden">
            {line}
            <ChevronUp aria-hidden className="size-3 shrink-0 group-open/working:rotate-180" />
          </summary>
          <div className="max-h-48 overflow-auto pb-2">
            <Activity entries={activity} stopped={false} />
          </div>
        </details>
      ) : (
        <p className="flex min-h-7 items-center gap-2">{line}</p>
      )}
    </div>
  )
}
