import { Timer, Coins, Wrench, LockKeyhole } from 'lucide-react'
import { base, label, usePages, type Turn } from '../api'
import { Button } from '../ui/Button'
import { Notice } from '../ui/Notice'
import { ActivityRow } from './ActivityRow'
import type { FeedProps } from './Activity'
export const Turns = ({ workspace, query, search }: FeedProps) => {
  const turns = usePages<Turn>('turns', base + '/turns' + query, 40, true)
  if (turns.error || turns.isPending) {
    return <Notice loading error={turns.error} />
  }
  const bots = new Map(workspace.bots.map((bot) => [bot.id, bot]))
  const rows = turns.data.pages
    .flat()
    .filter((turn) =>
      [
        bots.get(turn.bot_id)?.display_name,
        turn.trigger,
        turn.prompt,
        turn.source,
        turn.id,
        turn.correlation_id,
        turn.outcome ?? 'running',
      ]
        .join(' ')
        .toLowerCase()
        .includes(search),
    )
  return (
    <div className="box divide-y">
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
                <span
                  className="turn-outcome"
                  data-outcome={turn.outcome?.split('.').at(-1) ?? 'running'}
                >
                  {label(turn.outcome?.split('.').at(-1) ?? 'running')}
                </span>
              }
              stats={
                <span className="turn-stats">
                  {turn.completed_at && (
                    <span className="stat">
                      <Timer />
                      {((Date.parse(turn.completed_at) - Date.parse(turn.occurred_at)) / 1000).toFixed(
                        1,
                      )}
                      s
                    </span>
                  )}
                  {usage && (
                    <>
                      <span className="stat">
                        <Coins />
                        {(usage.input_tokens + usage.output_tokens).toLocaleString()} tokens
                      </span>
                      <span className="stat">
                        <Wrench />
                        {usage.tool_calls} {usage.tool_calls === 1 ? 'tool call' : 'tool calls'}
                      </span>
                    </>
                  )}
                </span>
              }
            >
              {turn.private ? (
                <p className="stat text-muted-foreground">
                  <LockKeyhole />
                  Private input hidden
                </p>
              ) : turn.prompt ? (
                <>
                  <b>Triggering prompt</b>
                  <p className="whitespace-pre-wrap break-words my-2">{turn.prompt}</p>
                </>
              ) : (
                <p>No prompt recorded</p>
              )}
              <dl className="facts">
                {usage && (
                  <>
                    <dt>Model requests</dt>
                    <dd>{usage.requests}</dd>
                    <dt>Input / output</dt>
                    <dd>
                      {usage.input_tokens} / {usage.output_tokens}
                    </dd>
                    {usage.cost_usd !== null && (
                      <>
                        <dt>Cost</dt>
                        <dd>${usage.cost_usd}</dd>
                      </>
                    )}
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
              </dl>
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
    </div>
  )
}
