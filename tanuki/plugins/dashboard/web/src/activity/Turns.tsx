import { formatCost } from './pricing'
import { cn } from '@/lib/utils'
import { feedLayout, filtersLayout, statsLayout, statusLayout } from './layout'
import { FeedSkeleton } from './FeedSkeleton'
import { useState } from 'react'
import { ActivityDetails } from './ActivityDetails'
import { Badge } from '@/components/ui/badge'
import { Card } from '@/components/ui/card'
import { Timer, Coins, Wrench, LockKeyhole } from 'lucide-react'
import { base, label, dateTime, usePages, type Turn } from '../api'
import { Button } from '@/components/ui/button'
import { Notice } from '../ui/Notice'
import { ActivityRow } from './ActivityRow'
import type { FeedProps } from './Activity'
const outcome = (turn: Turn) => turn.outcome?.split('.').at(-1) ?? 'running'
const tone =
  'text-success data-[outcome=running]:text-chart-3 data-[outcome=skipped]:text-muted-foreground data-[outcome=failed]:text-destructive'
export const Turns = ({ workspace, query, search }: FeedProps) => {
  const [selected, setSelected] = useState('all')
  const turns = usePages<Turn>('turns', base + '/turns' + query, 40, true)
  if (turns.error || turns.isPending) {
    return turns.error ? (
      <Notice error={turns.error} retry={() => void turns.refetch()} />
    ) : (
      <FeedSkeleton events={false} />
    )
  }
  const bots = new Map(workspace.bots.map((bot) => [bot.id, bot]))
  const matching = turns.data.pages
    .flat()
    .filter((turn) =>
      [
        bots.get(turn.bot_id)?.display_name,
        turn.trigger,
        turn.private ? null : turn.prompt,
        turn.source,
        turn.id,
        turn.correlation_id,
        turn.outcome ?? 'running',
      ]
        .join(' ')
        .toLowerCase()
        .includes(search),
    )
  const rows = selected === 'all' ? matching : matching.filter((turn) => outcome(turn) === selected)
  const counts = new Map<string, number>()
  for (const turn of matching) {
    const status = outcome(turn)
    counts.set(status, (counts.get(status) ?? 0) + 1)
  }
  if (selected !== 'all' && !counts.has(selected)) {
    counts.set(selected, 0)
  }
  return (
    <Card className={feedLayout}>
      <div className={filtersLayout} role="group" aria-label="Filter loaded turns by outcome">
        {[['all', matching.length] as const, ...counts].map(([status, count]) => (
          <Button
            key={status}
            variant="ghost"
            size="sm"
            className="border border-transparent text-xs text-muted-foreground aria-pressed:border-border aria-pressed:bg-card aria-pressed:text-foreground aria-pressed:shadow-xs"
            aria-pressed={selected === status}
            onClick={() => setSelected(status)}
          >
            {status !== 'all' && (
              <span className={tone + ' size-1.5 rounded-full bg-current'} data-outcome={status} />
            )}
            {status === 'all' ? 'All turns' : label(status)}{' '}
            <span className="text-muted-foreground tabular-nums">{count}</span>
          </Button>
        ))}
        <div
          className="ml-auto mr-1 hidden min-w-0 justify-end items-center gap-1 overflow-hidden sm:flex"
          aria-hidden
        >
          {matching
            .slice(0, 40)
            .reverse()
            .map((turn) => (
              <span
                key={turn.id}
                title={dateTime(turn.occurred_at) + ' · ' + label(outcome(turn))}
                data-outcome={outcome(turn)}
                className={tone + ' h-5 w-1 shrink-0 rounded-sm bg-current opacity-75'}
              />
            ))}
        </div>
      </div>
      {rows.map((turn) => {
        const bot = bots.get(turn.bot_id)
        const usage = turn.usage
        return (
          bot && (
            <ActivityRow
              key={turn.id}
              bot={bot}
              event={turn.trigger}
              at={turn.occurred_at}
              status={
                <Badge
                  variant="secondary"
                  className={cn(
                    tone,
                    statusLayout,
                    'bg-current/10 before:size-1.5 before:rounded-full before:bg-current',
                  )}
                  data-outcome={outcome(turn)}
                >
                  {label(outcome(turn))}
                </Badge>
              }
              stats={
                <span className={statsLayout}>
                  {turn.completed_at && (
                    <span className="inline-flex items-center gap-1.5 [&_svg]:size-3.5">
                      <Timer />
                      {((Date.parse(turn.completed_at) - Date.parse(turn.occurred_at)) / 1000).toFixed(
                        1,
                      )}
                      s
                    </span>
                  )}
                  {usage && (
                    <>
                      <span className="inline-flex items-center gap-1.5 @4xl:col-start-2 [&_svg]:size-3.5">
                        <Coins />
                        {(usage.input_tokens + usage.output_tokens).toLocaleString()} tokens
                      </span>
                      <span className="hidden @md:inline-flex items-center gap-1.5 [&_svg]:size-3.5">
                        <Wrench />
                        {usage.tool_calls} {usage.tool_calls === 1 ? 'tool call' : 'tool calls'}
                      </span>
                      <span
                        className="ml-auto font-semibold text-foreground @4xl:text-right"
                        title={usage.cost_usd === null ? 'Price unavailable' : 'Estimated cost in USD'}
                      >
                        <span className="sr-only">Estimated cost </span>
                        {formatCost(usage.cost_usd)}
                      </span>
                    </>
                  )}
                </span>
              }
            >
              {turn.private ? (
                <p className="inline-flex items-center gap-1.5 [&_svg]:size-3.5 text-muted-foreground">
                  <LockKeyhole />
                  Private input hidden
                </p>
              ) : turn.prompt ? (
                <>
                  <b>Triggering prompt</b>
                  <p className="my-2 whitespace-pre-wrap wrap-anywhere leading-relaxed">{turn.prompt}</p>
                </>
              ) : (
                <p>No prompt recorded</p>
              )}
              <ActivityDetails>
                {usage && (
                  <>
                    <dt>Model requests</dt>
                    <dd>{usage.requests}</dd>
                    <dt>Tool calls</dt>
                    <dd>{usage.tool_calls.toLocaleString()}</dd>
                    <dt>Input tokens</dt>
                    <dd>{usage.input_tokens.toLocaleString()}</dd>
                    <dt>Cache reads / writes (included in input)</dt>
                    <dd>
                      {usage.cache_read_tokens.toLocaleString()} /{' '}
                      {usage.cache_write_tokens.toLocaleString()}
                    </dd>
                    <dt>Output tokens</dt>
                    <dd>{usage.output_tokens.toLocaleString()}</dd>
                    <dt>Estimated cost (USD)</dt>
                    <dd>{usage.cost_usd === null ? 'Price unavailable' : '$' + usage.cost_usd}</dd>
                  </>
                )}
                <dt>Trigger</dt>
                <dd>{turn.trigger}</dd>
                <dt>Source</dt>
                <dd>{label(turn.source)}</dd>
                <dt>Turn ID</dt>
                <dd>{turn.id}</dd>
                <dt>Origin event</dt>
                <dd>{turn.origin_id}</dd>
                <dt>Correlation ID</dt>
                <dd>{turn.correlation_id}</dd>
                {turn.subscription_id && (
                  <>
                    <dt>Subscription</dt>
                    <dd>{turn.subscription_id}</dd>
                  </>
                )}
              </ActivityDetails>
            </ActivityRow>
          )
        )
      })}
      {!rows.length && <Notice>No matching turns.</Notice>}
      {turns.hasNextPage && (
        <Button
          className="m-3"
          variant="secondary"
          disabled={turns.isFetching}
          onClick={() => void turns.fetchNextPage()}
        >
          Older turns
        </Button>
      )}
    </Card>
  )
}
