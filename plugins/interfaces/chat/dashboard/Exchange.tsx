import { UserMessage } from './UserMessage'
import { memo, useState } from 'react'
import { Check, Copy } from 'lucide-react'

import { dateTime, type Bot } from '@/api'
import { Button } from '@/components/ui/button'
import { Markdown } from '@/ui/Markdown'
import { Portrait } from '@/ui/Portrait'
import type { Message } from './threads'
export const Exchange = memo(
  ({ bot, message, awaitingApproval }: { bot: Bot; message: Message; awaitingApproval?: boolean }) => {
    const [copied, setCopied] = useState(false)
    const [failed, setFailed] = useState(false)
    return (
      <article className="my-7 grid grid-cols-1 gap-2.5">
        <UserMessage>{message.text}</UserMessage>
        <div className="flex gap-2 items-center">
          <Portrait bot={bot} size={32} />
          <strong className="min-w-0 font-semibold wrap-anywhere">{bot.display_name}</strong>
          <time className="text-xs text-muted-foreground" dateTime={message.occurred_at}>
            {dateTime(message.occurred_at)}
          </time>
          {message.reply && (
            <Button
              variant="ghost"
              size="icon-sm"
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
        <div className="prose prose-sm text-[0.9375rem] leading-7 @lg:pl-10 dark:prose-invert max-w-none wrap-anywhere text-foreground prose-headings:text-foreground prose-strong:text-foreground prose-a:text-primary prose-code:text-foreground prose-pre:bg-muted prose-pre:text-foreground prose-blockquote:border-border">
          {message.reply ? (
            <Markdown>{message.reply}</Markdown>
          ) : (
            <p className="text-muted-foreground">
              {!message.outcome
                ? awaitingApproval
                  ? 'Waiting for tool approval…'
                  : 'Thinking…'
                : message.outcome.endsWith('failed')
                  ? 'The run failed. Try sending your message again.'
                  : message.outcome.endsWith('skipped')
                    ? 'This turn was skipped.'
                    : 'No text returned.'}
            </p>
          )}
        </div>
      </article>
    )
  },
)
