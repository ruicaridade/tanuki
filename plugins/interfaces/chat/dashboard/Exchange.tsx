import { UserMessage } from './UserMessage'
import { memo, useState } from 'react'
import { Check, Copy } from 'lucide-react'

import { dateTime, type Bot } from '@/api'
import { Button } from '@/components/ui/button'
import { Markdown } from '@/ui/Markdown'
import { Portrait } from '@/ui/Portrait'
import { Activity } from './Activity'
import type { Message } from './threads'

const describe = (message: Message, awaitingApproval?: boolean) => {
  if (message.stopped) {
    return 'You stopped this.'
  }
  if (!message.outcome) {
    return awaitingApproval
      ? 'Waiting for tool approval…'
      : message.activity?.length
        ? 'Working…'
        : 'Thinking…'
  }
  if (message.outcome.endsWith('failed')) {
    return 'The run failed. Try sending your message again.'
  }
  return message.outcome.endsWith('skipped') ? 'This turn was skipped.' : 'No reply.'
}

export const Exchange = memo(
  ({ bot, message, awaitingApproval }: { bot: Bot; message: Message; awaitingApproval?: boolean }) => {
    const [copied, setCopied] = useState(false)
    const [failed, setFailed] = useState(false)
    return (
      <article className="group/exchange my-7 grid grid-cols-1 gap-1.5">
        <UserMessage>{message.text}</UserMessage>
        <div className="flex gap-2 items-center">
          <Portrait bot={bot} size={22} />
          <strong className="min-w-0 font-semibold wrap-anywhere">{bot.display_name}</strong>
          <time className="text-xs text-muted-foreground" dateTime={message.occurred_at}>
            {dateTime(message.occurred_at)}
          </time>
          {message.reply && (
            <Button
              variant="ghost"
              size="icon-xs"
              className="pointer-fine:opacity-0 group-hover/exchange:opacity-100 focus-visible:opacity-100"
              aria-label={copied ? 'Copied' : 'Copy reply'}
              title={copied ? 'Copied' : 'Copy reply'}
              onClick={async () => {
                if (!message.reply) {
                  return
                }
                try {
                  await navigator.clipboard.writeText(message.reply)
                  setCopied(true)
                  setFailed(false)
                  setTimeout(() => setCopied(false), 1500)
                } catch {
                  setFailed(true)
                }
              }}
            >
              {copied ? <Check /> : <Copy />}
            </Button>
          )}
        </div>
        {failed && <span role="alert">Couldn’t copy. Select the reply to copy it manually.</span>}
        <div className="prose prose-sm text-base @lg:pl-7.5 dark:prose-invert max-w-none wrap-anywhere text-foreground prose-headings:text-foreground prose-strong:text-foreground prose-a:text-primary prose-code:text-foreground prose-pre:bg-muted prose-pre:text-foreground prose-blockquote:border-border">
          {message.reply ? (
            <Markdown>{message.reply}</Markdown>
          ) : (
            <>
              {message.activity && (
                <Activity entries={message.activity} stopped={message.outcome !== null} />
              )}
              <p className="text-muted-foreground">{describe(message, awaitingApproval)}</p>
            </>
          )}
        </div>
      </article>
    )
  },
)
