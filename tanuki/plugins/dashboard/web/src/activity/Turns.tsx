import { ActivityDetails } from './ActivityDetails'
import { Badge } from '@/components/ui/badge'
import { Card } from '@/components/ui/card'
import { Timer, Coins, Wrench, LockKeyhole } from 'lucide-react'
import { base, label, usePages, type Turn } from '../api'
import { Button } from '@/components/ui/button'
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
    <Card className="gap-0 py-0 divide-y [&>button]:self-start">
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
                  className="justify-self-end rounded-full bg-current/10 text-success before:size-1.5 before:rounded-full before:bg-current data-[outcome=running]:text-chart-3 data-[outcome=skipped]:text-muted-foreground data-[outcome=failed]:text-destructive @xl:justify-self-start"
                  data-outcome={turn.outcome?.split('.').at(-1) ?? 'running'}
                >
                  {label(turn.outcome?.split('.').at(-1) ?? 'running')}
                </Badge>
              }
              stats={
                <span className="col-span-full row-start-3 flex flex-wrap items-center gap-x-4 gap-y-1 tabular-nums @xl:col-start-2 @xl:row-start-2 @4xl:col-start-4 @4xl:col-end-5 @4xl:row-start-1 @4xl:justify-end">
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
                      <span className="inline-flex items-center gap-1.5 [&_svg]:size-3.5">
                        <Coins />
                        {(usage.input_tokens + usage.output_tokens).toLocaleString()} tokens
                      </span>
                      <span className="inline-flex items-center gap-1.5 [&_svg]:size-3.5">
                        <Wrench />
                        {usage.tool_calls} {usage.tool_calls === 1 ? 'tool call' : 'tool calls'}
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
                  <p className="whitespace-pre-wrap break-words my-2">{turn.prompt}</p>
                </>
              ) : (
                <p>No prompt recorded</p>
              )}
              <ActivityDetails>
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
