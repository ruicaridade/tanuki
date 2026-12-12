import { Timer, Coins, Wrench } from 'lucide-react'
import { dateTime, label, type Turn } from '../api'
export const Exchange = ({ turn, expanded }: { turn: Turn; expanded: boolean }) => {
  const usage = turn.usage
  return (
    <article className="grid gap-3 min-w-0">
      <time className="text-xs text-muted-foreground text-center" dateTime={turn.occurred_at}>
        {dateTime(turn.occurred_at)}
      </time>
      <p className="bubble mine">{turn.prompt}</p>
      <p className="bubble">{turn.outcome ? turn.reply || 'No response text' : 'Running…'}</p>
      <div className="flex flex-wrap items-center gap-3 text-xs text-muted-foreground">
        <span className={turn.outcome?.endsWith('failed') ? 'text-danger' : 'text-primary'}>
          {label(turn.outcome?.split('.').at(-1) ?? 'running')}
        </span>
        {turn.completed_at && (
          <span className="stat">
            <Timer />
            {((Date.parse(turn.completed_at) - Date.parse(turn.occurred_at)) / 1000).toFixed(1)}s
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
              {usage.tool_calls} tool calls
            </span>
          </>
        )}
      </div>
      <details open={expanded}>
        <summary className="text-muted-foreground text-xs">Turn details</summary>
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
      </details>
    </article>
  )
}
