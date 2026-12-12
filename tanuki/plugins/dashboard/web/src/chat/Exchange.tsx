import { lazy, memo, Suspense, useState } from 'react'
import { Check, Copy } from 'lucide-react'

import { dateTime, type Bot } from '../api'
import { Button } from '../ui/Button'
import { Portrait } from '../ui/Portrait'
import type { Message } from './threads'
const Markdown = lazy(() => import('react-markdown'))
const renderers = {
  img: ({ alt }: { alt?: string }) => <span>{alt}</span>,
  a: ({ href, children }: { href?: string; children?: React.ReactNode }) =>
    href && /^https?:\/\//i.test(href) ? (
      <a href={href} target="_blank" rel="noopener noreferrer">
        {children}
      </a>
    ) : (
      <span>{children}</span>
    ),
}
export const Exchange = memo(({ bot, message }: { bot: Bot; message: Message }) => {
  const [copied, setCopied] = useState(false)
  const [failed, setFailed] = useState(false)
  return (
    <article className="exchange">
      <p className="question">{message.text}</p>
      <div className="flex gap-2 items-center">
        <Portrait bot={bot} size={28} />
        <strong>{bot.display_name}</strong>
        <time className="text-xs text-muted-foreground" dateTime={message.occurred_at}>
          {dateTime(message.occurred_at)}
        </time>
        {message.reply && (
          <Button
            variant="ghost"
            size="smallIcon"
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
      <div className="reply">
        {message.reply ? (
          <Suspense fallback={<div className="prose-text">{message.reply}</div>}>
            <Markdown skipHtml components={renderers}>
              {message.reply}
            </Markdown>
          </Suspense>
        ) : (
          <p className="text-muted-foreground">
            {!message.outcome
              ? 'Thinking…'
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
})
