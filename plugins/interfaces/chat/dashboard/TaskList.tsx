import { ChevronRight } from 'lucide-react'
import type { Workspace } from '@/api'
import { Markdown } from '@/ui/Markdown'
import { Portrait } from '@/ui/Portrait'
import type { Task } from './threads'

const statuses: Record<Task['status'], string> = {
  queued: 'Queued',
  running: 'Working',
  waiting: 'Waiting',
  completed: 'Done',
  failed: 'Failed',
  skipped: 'Skipped',
  stopped: 'Stopped',
}

export const TaskList = ({ tasks, workspace }: { tasks: Task[]; workspace: Workspace }) =>
  !!tasks.length && (
    <ul className="my-1.5 grid min-w-0 grid-cols-1 divide-y rounded-xl bg-background/60">
      {tasks.map((task) => {
        const bot = workspace.bots.find(({ name }) => name === task.bot)
        return (
          <li key={task.id}>
            <details className="group/task">
              <summary className="flex cursor-pointer list-none items-center gap-2 px-3 py-2 text-sm [&::-webkit-details-marker]:hidden">
                {bot && <Portrait bot={bot} size={20} />}
                <strong className="shrink-0 font-medium">{task.bot_display_name}</strong>
                <span className="min-w-0 flex-1 truncate text-muted-foreground group-open/task:invisible">
                  {task.text}
                </span>
                <span
                  className={
                    'shrink-0 text-xs ' +
                    (task.status === 'failed' ? 'text-destructive' : 'text-muted-foreground')
                  }
                >
                  {task.awaiting_approval ? 'Needs approval' : statuses[task.status]}
                </span>
                <ChevronRight
                  aria-hidden
                  className="size-3.5 shrink-0 text-muted-foreground group-open/task:rotate-90"
                />
              </summary>
              <div className="grid gap-3 px-3 pb-3 text-sm wrap-anywhere">
                <p className="whitespace-pre-wrap text-muted-foreground">{task.text}</p>
                {task.result && (
                  <div className="prose prose-sm max-w-none dark:prose-invert">
                    <Markdown>{task.result}</Markdown>
                  </div>
                )}
              </div>
            </details>
          </li>
        )
      })}
    </ul>
  )
