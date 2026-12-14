import { useQuery } from '@tanstack/react-query'
import { ChevronRight } from 'lucide-react'
import { Card } from '@/components/ui/card'
import { Notice } from '@/ui/Notice'
import { Portrait } from '@/ui/Portrait'
import { base, request, type UsageReport, type Workspace } from '../api'
import { href } from '../navigation'
import { mobileBreakdown, usageMetric, usageMetrics, usageRow } from './layout'
import { averageCost, formatCost } from './pricing'
import { UsageSkeleton } from './UsageSkeleton'

type Props = { workspace: Workspace; query: string; days: string }

export const Usage = ({ workspace, query, days }: Props) => {
  const report = useQuery({
    queryKey: ['usage', query],
    queryFn: () => request<UsageReport>(base + '/usage' + query),
    refetchInterval: 60000,
  })
  if (report.error) {
    return <Notice error={report.error} retry={() => void report.refetch()} />
  }
  if (report.isPending) {
    return <UsageSkeleton />
  }
  const { total, bots } = report.data
  if (!total.turns) {
    return <Notice>No completed turns in this period. Try a longer time period or another bot.</Notice>
  }
  const directory = new Map(workspace.bots.map((bot) => [bot.id, bot]))
  const metrics = [
    [
      'Estimated cost',
      formatCost(total.cost_usd),
      total.priced === total.turns
        ? 'USD'
        : total.priced.toLocaleString() + ' of ' + total.turns.toLocaleString() + ' priced',
    ],
    ['Average cost', averageCost(total), 'Per priced turn'],
    [
      'Total tokens',
      total.metered ? (total.input_tokens + total.output_tokens).toLocaleString() : '—',
      total.metered
        ? total.input_tokens.toLocaleString() + ' in · ' + total.output_tokens.toLocaleString() + ' out'
        : 'No token data',
    ],
    [
      'Completed turns',
      total.turns.toLocaleString(),
      bots.length.toLocaleString() + (bots.length === 1 ? ' active bot' : ' active bots'),
    ],
  ]
  return (
    <div className="grid min-w-0 gap-6 tabular-nums">
      <dl className={usageMetrics}>
        {metrics.map(([name, value, detail], index) => (
          <div key={name} className={usageMetric}>
            <dt className="text-sm font-medium sm:text-xs sm:text-muted-foreground">{name}</dt>
            <dd
              className={
                (index === 0 ? 'text-3xl' : 'text-base') + ' font-semibold tracking-tight sm:text-2xl'
              }
            >
              {value}
            </dd>
            <dd className="col-span-full text-xs text-muted-foreground">{detail}</dd>
          </div>
        ))}
      </dl>
      <section>
        <h2 className="mb-3 text-base font-semibold">Cost by bot</h2>
        <Card className="gap-0 divide-y overflow-hidden py-0 shadow-xs">
          <div
            className={
              usageRow +
              ' hidden bg-sidebar text-right text-xs font-medium text-muted-foreground lg:grid lg:py-3'
            }
            aria-hidden
          >
            <span className="text-left">Bot</span>
            <span>Turns</span>
            <span>Input tokens</span>
            <span>Output tokens</span>
            <span>Avg. per turn</span>
            <span>Est. cost</span>
          </div>
          {bots.map((row) => {
            const bot = directory.get(row.bot_id)
            if (!bot) {
              return null
            }
            const share = Number(total.cost_usd) > 0 ? Number(row.cost_usd) / Number(total.cost_usd) : 0
            return (
              <a
                key={bot.id}
                href={href('activity', 'turns', bot.id, days)}
                className={
                  usageRow +
                  ' text-right text-sm transition-colors hover:bg-muted/60 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-ring'
                }
              >
                <div className="flex min-w-0 items-center gap-3 text-left">
                  <Portrait bot={bot} size={36} />
                  <div className="grid min-w-0 flex-1 gap-1.5">
                    <span className="sr-only">View turns for </span>
                    <strong className="truncate font-semibold">{bot.display_name}</strong>
                    <div aria-hidden className="h-1 max-w-44 overflow-hidden rounded-full bg-muted">
                      <div
                        className="h-full rounded-full bg-primary"
                        style={{ width: share * 100 + '%' }}
                      />
                    </div>
                  </div>
                </div>
                <span className="hidden lg:block">
                  <span className="sr-only">Completed turns </span>
                  {row.turns.toLocaleString()}
                </span>
                <span className="hidden lg:block">
                  <span className="sr-only">Input tokens </span>
                  {row.metered ? row.input_tokens.toLocaleString() : '—'}
                </span>
                <span className="hidden lg:block">
                  <span className="sr-only">Output tokens </span>
                  {row.metered ? row.output_tokens.toLocaleString() : '—'}
                </span>
                <span className="hidden lg:block">
                  <span className="sr-only">Average cost per priced turn </span>
                  {averageCost(row)}
                </span>
                <span className="font-semibold">
                  <span className="sr-only">Estimated cost </span>
                  {formatCost(row.cost_usd)}
                  {row.priced < row.turns && (
                    <span className="block text-xs font-normal text-muted-foreground">
                      {row.priced} of {row.turns} priced
                    </span>
                  )}
                </span>
                <ChevronRight aria-hidden size={16} className="text-muted-foreground" />
                <span className={mobileBreakdown}>
                  <span className="grid gap-1">
                    Turns
                    <strong className="text-sm font-medium text-foreground">
                      {row.turns.toLocaleString()}
                    </strong>
                  </span>
                  <span className="grid gap-1">
                    Tokens
                    <strong className="text-sm font-medium text-foreground">
                      {row.metered ? (row.input_tokens + row.output_tokens).toLocaleString() : '—'}
                    </strong>
                  </span>
                  <span className="grid gap-1 text-right">
                    Avg. / turn
                    <strong className="text-sm font-medium text-foreground">{averageCost(row)}</strong>
                  </span>
                </span>
              </a>
            )
          })}
        </Card>
        <p className="mt-3 text-xs leading-relaxed text-muted-foreground">
          Estimates use recorded model costs in USD for visible, completed turns started in this period.{' '}
          Only retained activity is included.
          {total.priced < total.turns && ' Turns without a price are excluded from costs and averages.'}
          {total.metered < total.turns &&
            ' Token counts are missing for ' +
              (total.turns - total.metered).toLocaleString() +
              ' of these turns.'}
        </p>
      </section>
    </div>
  )
}
