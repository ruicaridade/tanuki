import { UsersRound } from 'lucide-react'
import { href } from '@/navigation'
import { untitled } from '@/teams/threads'
import { ThreadState } from './ThreadState'
import { teamItem } from './teamItem'
import type { TeamRowItem } from './teamThreads'

type Props = { thread: TeamRowItem; selected: boolean }
export const TeamRow = ({ thread, selected }: Props) => (
  <a
    href={href('chat', teamItem(thread.team), thread.id)}
    aria-current={selected ? 'page' : undefined}
    className="grid gap-1 rounded-lg px-2.5 py-2 transition-colors duration-75 hover:bg-muted/70 focus-visible:-outline-offset-2 aria-[current=page]:bg-secondary"
  >
    <div className="flex items-center gap-1.5 text-xs text-muted-foreground">
      <span className="grid size-4.5 shrink-0 place-items-center rounded-[28%] bg-muted">
        <UsersRound size={11} aria-hidden />
      </span>
      <span className="flex-1 truncate">{thread.team}</span>
      <ThreadState thread={thread} />
    </div>
    <span className="truncate font-medium leading-5">{thread.title || untitled}</span>
  </a>
)
