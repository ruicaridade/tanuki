import { useState } from 'react'
import { base, label, timeAgo, usePages, type Turn } from '../api'
import { Button } from '../ui/Button'
import { Notice } from '../ui/Notice'
import { Portrait } from '../ui/Portrait'
import type { FeedProps } from './Activity'
import { Thread } from './Thread'
export const Threads = ({ workspace, query, search, single }: FeedProps & { single: boolean }) => {
  const turns = usePages<Turn>('turns', base + '/turns' + query, 40, true)
  const [selection, setSelection] = useState('')
  const key = (turn: Turn) => (single ? turn.id : turn.bot_id + turn.conversation)
  const seen = new Set<string>()
  const rows = (turns.data?.pages.flat() ?? []).filter((turn) => {
    if (
      seen.has(key(turn)) ||
      ![turn.prompt, turn.reply, turn.source, turn.id, turn.correlation_id, turn.outcome ?? 'running']
        .join(' ')
        .toLowerCase()
        .includes(search)
    ) {
      return false
    }
    seen.add(key(turn))
    return true
  })
  const selected = rows.find((turn) => key(turn) === selection)
  const current = selected ?? rows[0]
  const active = workspace.bots.find((bot) => bot.id === current?.bot_id)
  if (turns.error || turns.isPending) {
    return <Notice error={turns.error} loading />
  }
  return (
    <div className={'threads box ' + (selected ? 'selected' : '')}>
      <div className="rail">
        {rows.map((turn) => {
          const bot = workspace.bots.find((item) => item.id === turn.bot_id)
          return (
            bot && (
              <button
                className="thread"
                key={key(turn)}
                aria-pressed={key(turn) === (current && key(current))}
                onClick={() => setSelection(key(turn))}
              >
                <Portrait bot={bot} size={34} />
                <span className="min-w-0 grid gap-1">
                  <span className="flex gap-2 items-center">
                    <strong className="truncate">{bot.display_name}</strong>
                    <time
                      className="ml-auto text-xs text-muted-foreground shrink-0"
                      dateTime={turn.occurred_at}
                    >
                      {timeAgo(turn.occurred_at)}
                    </time>
                  </span>
                  <span className="truncate">{turn.prompt}</span>
                  <span className="text-xs text-muted-foreground flex items-center gap-2">
                    {label(turn.source)}
                    <span aria-hidden>·</span>
                    <span
                      className={
                        !turn.outcome
                          ? 'text-primary'
                          : turn.outcome.endsWith('failed')
                            ? 'text-danger'
                            : ''
                      }
                    >
                      {turn.outcome ? label(turn.outcome.split('.').at(-1) ?? '') : 'Running'}
                    </span>
                  </span>
                </span>
              </button>
            )
          )
        })}
        {!rows.length && <Notice>No matching activity.</Notice>}
        {turns.hasNextPage && (
          <Button
            className="m-3"
            variant="secondary"
            disabled={turns.isFetching}
            onClick={() => void turns.fetchNextPage()}
          >
            Load more
          </Button>
        )}
      </div>
      {active && current ? (
        <Thread
          key={key(current)}
          bot={active}
          current={current}
          single={single}
          back={() => setSelection('')}
        />
      ) : (
        <Notice>Start a chat or run a workflow to see it here.</Notice>
      )}
    </div>
  )
}
