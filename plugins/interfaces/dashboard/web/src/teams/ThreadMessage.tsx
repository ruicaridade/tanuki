import { useState } from 'react'
import { cn } from '@/lib/utils'
import type { Workspace } from '../api'
import { href } from '../navigation'
import { Markdown } from '../ui/Markdown'
import { Portrait } from '../ui/Portrait'
import type { Team } from './teams'
import { toneOf, type Message, type Pending, type Typing } from './threads'

const longText = 900
const pendingText: Record<Pending, string> = {
  running: 'is working…',
  waiting: 'is waiting for a teammate',
  queued: 'will start soon',
}
const prose =
  'prose prose-sm max-w-none text-[0.9375rem] leading-relaxed wrap-anywhere text-foreground dark:prose-invert prose-headings:text-foreground prose-strong:text-foreground prose-a:text-primary prose-code:text-foreground prose-pre:bg-background/60 prose-pre:text-foreground [&_p]:my-1.5 [&>:first-child]:mt-0 [&>:last-child]:mb-0'
const clock = (iso: string) =>
  new Date(iso).toLocaleTimeString(undefined, { hour: 'numeric', minute: '2-digit' })

type Shown = { workspace: Workspace; bot?: string; name: string; hidden?: boolean }
const Face = ({ workspace, bot, name, hidden }: Shown) => {
  const found = workspace.bots.find((item) => item.name === bot)
  if (hidden) {
    return <span className="w-8 shrink-0" />
  }
  return found ? (
    <Portrait bot={found} size={32} />
  ) : (
    <span
      aria-hidden
      className="grid size-8 shrink-0 place-items-center rounded-full bg-muted text-sm font-semibold text-muted-foreground uppercase"
    >
      {name.slice(0, 1)}
    </span>
  )
}

type Props = { message: Message; follows: boolean; workspace: Workspace; team: Team }
export const ThreadMessage = ({ message, follows, workspace, team }: Props) => {
  const [open, setOpen] = useState(message.text.length <= longText)
  const { own, bot, quoted } = message
  const tone = toneOf(team, bot)
  return (
    <article className={cn('flex items-start gap-2', own && 'justify-end', follows ? 'mt-1' : 'mt-4')}>
      {!own && <Face workspace={workspace} bot={bot} name={message.name} hidden={follows} />}
      <div className={cn('grid max-w-[85%] min-w-0 gap-1', own && 'justify-items-end')}>
        <div
          className={cn(
            'grid min-w-0 gap-1 rounded-2xl px-3.5 py-2',
            own ? 'bg-accent' : tone.bubble,
            !follows && (own ? 'rounded-tr-sm' : 'rounded-tl-sm'),
          )}
        >
          {!own && !follows && (
            <strong className={cn('text-sm font-semibold', tone.name)}>{message.name}</strong>
          )}
          {own && !follows && <span className="sr-only">You</span>}
          {quoted && (
            <blockquote className="my-0.5 min-w-0 rounded-md bg-background/50 px-2.5 py-1.5 text-xs">
              <strong className="font-semibold">{quoted.name}</strong>
              <p className="line-clamp-2 text-muted-foreground wrap-anywhere">{quoted.text}</p>
            </blockquote>
          )}
          {bot && message.to.length > 0 && (
            <p className="text-[0.9375rem]">
              {message.to.map((to) => (
                <span key={to.bot} className={cn('font-medium', toneOf(team, to.bot).name)}>
                  {to.bot === bot ? '@a copy of me' : '@' + to.display_name}
                </span>
              ))}
              {message.check && ' please check this:'}
            </p>
          )}
          <div className={cn(!open && 'max-h-52 overflow-hidden mask-b-from-60%')}>
            {bot ? (
              <div className={prose}>
                <Markdown>{message.text || 'No text returned.'}</Markdown>
              </div>
            ) : (
              <p className="text-[0.9375rem] leading-relaxed whitespace-pre-wrap wrap-anywhere">
                {message.text}
              </p>
            )}
          </div>
          <div className="flex items-center gap-3 text-[0.6875rem] text-muted-foreground">
            {!open && (
              <button
                type="button"
                className="text-xs font-medium text-foreground hover:underline"
                onClick={() => setOpen(true)}
              >
                Read more
              </button>
            )}
            {message.failed && <span className="text-destructive">Couldn’t finish</span>}
            <time className="ml-auto" dateTime={message.at}>
              {clock(message.at)}
            </time>
          </div>
        </div>
        {message.problems.map((problem) => (
          <p key={problem} role="alert" className="px-2 text-xs text-destructive">
            {problem}
          </p>
        ))}
      </div>
    </article>
  )
}

export const TypingMessage = ({
  typing,
  workspace,
  team,
}: {
  typing: Typing
  workspace: Workspace
  team: Team
}) => {
  const tone = toneOf(team, typing.bot)
  return (
    <div className="mt-4 flex items-start gap-2">
      <Face workspace={workspace} bot={typing.bot} name={typing.display_name} />
      <p
        className={cn(
          'flex flex-wrap items-center gap-x-1.5 rounded-2xl rounded-tl-sm px-3.5 py-2 text-sm text-muted-foreground',
          tone.bubble,
        )}
      >
        <strong className={cn('font-semibold', tone.name)}>{typing.display_name}</strong>
        {typing.awaitingApproval ? (
          <a className="underline" href={href('bots', typing.bot, 'permissions')}>
            needs approval to go on
          </a>
        ) : (
          <span className={cn(typing.status === 'running' && 'animate-pulse')}>
            {pendingText[typing.status]}
          </span>
        )}
      </p>
    </div>
  )
}
