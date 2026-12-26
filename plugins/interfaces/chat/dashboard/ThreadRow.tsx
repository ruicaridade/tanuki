import { Archive, ArchiveRestore } from 'lucide-react'
import type { Bot } from '@/api'
import { Button } from '@/components/ui/button'
import { href } from '@/navigation'
import { Portrait } from '@/ui/Portrait'
import { ThreadState } from './ThreadState'
import { canAcknowledge, ThreadStatus, type Thread } from './threads'

type Props = {
  thread: Thread
  bot: Bot
  selected: boolean
  pending: boolean
  onAcknowledge: () => void
  onSettle: () => void
}

export const ThreadRow = ({ thread, bot, selected, pending, onAcknowledge, onSettle }: Props) => {
  const action = thread.archived ? 'Restore' : 'Settle'
  return (
    <div className="group/row relative">
      <a
        href={href('chat', bot.name, thread.id)}
        aria-current={selected ? 'page' : undefined}
        className="grid gap-1 rounded-lg px-2.5 py-2 transition-colors duration-75 hover:bg-muted/70 focus-visible:-outline-offset-2 aria-[current=page]:bg-secondary"
        onClick={(event) => {
          if (
            !event.ctrlKey &&
            !event.metaKey &&
            !event.shiftKey &&
            !event.altKey &&
            canAcknowledge(thread)
          ) {
            onAcknowledge()
          }
        }}
      >
        <div className="flex items-center gap-1.5 text-xs text-muted-foreground">
          <Portrait bot={bot} size={18} />
          <span className="flex-1 truncate">{bot.display_name}</span>
          <ThreadState thread={thread} />
        </div>
        <span className="truncate pr-6 font-medium leading-5">{thread.title}</span>
      </a>
      {thread.status !== ThreadStatus.Working && (
        <Button
          variant="ghost"
          size="icon-xs"
          className="absolute bottom-2 right-2 text-muted-foreground hover:text-foreground pointer-fine:opacity-0 group-hover/row:opacity-100 group-focus-within/row:opacity-100"
          disabled={pending}
          title={action + ' thread'}
          aria-label={action + ' ' + thread.title}
          onClick={onSettle}
        >
          {thread.archived ? <ArchiveRestore /> : <Archive />}
        </Button>
      )}
    </div>
  )
}
