import { memo, useState } from 'react'
import { Check, Copy } from 'lucide-react'
import type { Bot, Workspace } from '@/api'
import { Button } from '@/components/ui/button'
import { Markdown } from '@/ui/Markdown'
import { Portrait } from '@/ui/Portrait'
import { Bubble, type Position } from './Bubble'
import { TaskList } from './TaskList'
import type { Reply, Task } from './threads'

type Props = Position & { bot: Bot; workspace: Workspace; reply: Reply; tasks: Task[] }

export const BotReply = memo(({ bot, workspace, reply, tasks, first, last }: Props) => {
  const [copied, setCopied] = useState(false)
  const [failed, setFailed] = useState(false)
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(reply.text)
      setCopied(true)
      setFailed(false)
      setTimeout(() => setCopied(false), 1500)
    } catch {
      setFailed(true)
    }
  }
  return (
    <Bubble
      name={bot.display_name}
      at={reply.occurred_at}
      first={first}
      last={last}
      portrait={<Portrait bot={bot} size={28} />}
      actions={
        <Button
          variant="ghost"
          size="icon-xs"
          className="pointer-fine:opacity-0 group-hover/bubble:opacity-100 focus-visible:opacity-100"
          aria-label={copied ? 'Copied' : 'Copy reply'}
          title={copied ? 'Copied' : 'Copy reply'}
          onClick={() => void copy()}
        >
          {copied ? <Check /> : <Copy />}
        </Button>
      }
      attached={<TaskList tasks={tasks} workspace={workspace} />}
    >
      {failed && <span role="alert">Couldn’t copy. Select the reply to copy it manually.</span>}
      <div className="prose prose-sm text-base dark:prose-invert max-w-none wrap-anywhere text-foreground prose-headings:text-foreground prose-strong:text-foreground prose-a:text-primary prose-code:text-foreground prose-pre:bg-background/60 prose-pre:text-foreground prose-blockquote:border-border [&_p]:my-1.5 [&>:first-child]:mt-0 [&>:last-child]:mb-0">
        <Markdown>{reply.text}</Markdown>
      </div>
    </Bubble>
  )
})
