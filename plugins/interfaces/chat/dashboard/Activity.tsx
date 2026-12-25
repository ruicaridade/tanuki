import { Check, LoaderCircle, X } from 'lucide-react'
import { Markdown } from '@/ui/Markdown'
import type { ActivityEntry } from './threads'

const labels: Record<string, string> = {
  shell: 'Run a command',
  read: 'Read a file',
  search_files: 'Search files',
  edit: 'Edit a file',
  write: 'Write a file',
  web_fetch: 'Open a page',
  web_search: 'Search the web',
  todo_write: 'Update its plan',
  subagent: 'Ask a helper',
  start_tasks: 'Hand out tasks',
  delegate_tasks: 'Hand out tasks',
  open_team: 'Look up a team',
  stop_tasks: 'Stop its tasks',
  list_tasks: 'Check its tasks',
  tasks: 'Work on tasks',
  hand_off: 'Hand work to',
  skill: 'Use a skill',
  send_message: 'Send a message',
  list_channels: 'Look up channels',
}

const label = (tool: string) => {
  const words = tool.replaceAll('_', ' ')
  return labels[tool] ?? words.charAt(0).toUpperCase() + words.slice(1)
}

const statuses = {
  running: {
    icon: LoaderCircle,
    tone: 'text-chart-3 motion-safe:animate-spin',
    name: 'Running',
  },
  done: { icon: Check, tone: 'text-success', name: 'Done' },
  failed: { icon: X, tone: 'text-destructive', name: 'Failed' },
  stopped: { icon: X, tone: 'text-muted-foreground', name: 'Stopped' },
}

type Props = { entries: ActivityEntry[]; stopped: boolean }

export const Activity = ({ entries, stopped }: Props) =>
  entries.map((entry) => {
    if (entry.type === 'text') {
      return <Markdown key={entry.id}>{entry.text}</Markdown>
    }
    const {
      icon: Icon,
      tone,
      name,
    } = statuses[stopped && entry.status === 'running' ? 'stopped' : entry.status]
    return (
      <div
        key={entry.id}
        className="not-prose my-1 flex min-w-0 items-center gap-2 text-sm leading-6 text-muted-foreground"
      >
        <Icon className={'size-3.5 shrink-0 ' + tone} aria-label={name} />
        <span className="shrink-0">{label(entry.tool)}</span>
        {entry.detail && (
          <span className="truncate text-xs opacity-80" title={entry.detail}>
            {entry.detail}
          </span>
        )}
      </div>
    )
  })
