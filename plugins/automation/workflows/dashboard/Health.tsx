import { useQuery } from '@tanstack/react-query'
import { useState } from 'react'
import { ArrowUpRight } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { href } from '@/navigation'
import { ListSkeleton } from '@/ui/Loading'
import { Notice } from '@/ui/Notice'
import { PageToolbar } from '@/ui/PageHeader'
import { SearchInput } from '@/ui/SearchInput'
import { dateTime, request, type Workflow, type Workspace } from './api'
import { titleOf } from './workflow'

type Activity = {
  workflow_id: string
  last_activity: string
  runs: number
  failures: number
  attempts: number
  applied: number
  approved: number
  verified: number
  notices: number
  audits: number
  matches: number
  mismatches: number
  verification_cost: string
  repair_cost: string
  audit_cost: string
  unpriced: number
}

const dollars = new Intl.NumberFormat('en-US', {
  style: 'currency',
  currency: 'USD',
  maximumFractionDigits: 4,
})
const money = (amount: number) => (amount > 0 && amount < 0.0001 ? '<$0.0001' : dollars.format(amount))
const cost = (row: Activity) =>
  Number(row.verification_cost) + Number(row.repair_cost) + Number(row.audit_cost)

const Summary = ({ rows }: { rows: Activity[] }) => {
  const sum = (key: keyof Omit<Activity, 'workflow_id' | 'last_activity'>) =>
    rows.reduce((total, row) => total + Number(row[key]), 0)
  const runs = sum('runs')
  const failures = sum('failures')
  const repairs = sum('applied')
  const audits = sum('audits')
  const metrics = [
    [
      'No failure detected',
      runs ? `${runs - failures} / ${runs}` : '—',
      `${rows.filter((row) => row.runs > 0 && !row.failures).length} workflows with clean runs`,
    ],
    ['Applied repairs', repairs, `${repairs - sum('approved')} automatic · ${sum('approved')} approved`],
    [
      'Confirmed live',
      repairs ? `${sum('verified')} / ${repairs}` : '—',
      'Repairs confirmed by a later run',
    ],
    [
      'Sampled audits',
      audits,
      `${sum('mismatches')} mismatches · ${audits - sum('matches') - sum('mismatches')} unresolved`,
    ],
  ]
  return (
    <div className="grid gap-5">
      <dl className="grid grid-cols-2 gap-x-6 gap-y-6 lg:grid-cols-4">
        {metrics.map(([title, value, detail]) => (
          <div key={title} className="grid content-start gap-1">
            <dt className="text-xs text-muted-foreground">{title}</dt>
            <dd className="text-2xl font-semibold tracking-tight tabular-nums">{value}</dd>
            <dd className="text-xs text-muted-foreground">{detail}</dd>
          </div>
        ))}
      </dl>
      <div className="flex flex-wrap items-center gap-x-5 gap-y-1 border-t pt-4 text-xs text-muted-foreground tabular-nums">
        <strong className="font-medium text-foreground">
          Estimated spend {money(rows.reduce((total, row) => total + cost(row), 0))}
        </strong>
        <span>Verification {money(sum('verification_cost'))}</span>
        <span>Repair {money(sum('repair_cost'))}</span>
        <span>Audits {money(sum('audit_cost'))}</span>
        {sum('unpriced') > 0 && <span>{sum('unpriced')} unpriced turns excluded</span>}
      </div>
    </div>
  )
}

export const Health = ({ workspace, workflows }: { workspace: Workspace; workflows: Workflow[] }) => {
  const [days, setDays] = useState(7)
  const [search, setSearch] = useState('')
  const query = useQuery({
    queryKey: ['workflows', 'health', workspace.user.id, days],
    queryFn: () => request<Activity[]>('/plugins/maintenance/health?days=' + days),
    refetchInterval: 60000,
  })
  const byId = new Map(workflows.map((flow) => [flow.subscription.id, flow]))
  const bots = new Map(workspace.bots.map((bot) => [bot.id, bot.display_name]))
  const rows = (query.data ?? [])
    .map((row) => {
      const flow = byId.get(row.workflow_id)
      return {
        ...row,
        flow,
        name: flow ? titleOf(flow) : 'Workflow',
        bot: flow && bots.get(flow.bot_id),
      }
    })
    .sort((a, b) => b.notices - a.notices || b.failures - a.failures)
  const filtered = rows.filter((row) =>
    [row.name, row.bot].join(' ').toLowerCase().includes(search.trim().toLowerCase()),
  )
  return (
    <div className="mx-auto grid w-full max-w-6xl min-w-0 gap-8 px-4 py-6 md:px-8 md:py-8">
      <PageToolbar>
        <div className="order-last ml-auto flex gap-1" role="group" aria-label="Time period">
          {[7, 30].map((value) => (
            <Button
              key={value}
              size="sm"
              variant={days === value ? 'secondary' : 'ghost'}
              aria-pressed={days === value}
              onClick={() => setDays(value)}
            >
              {value} days
            </Button>
          ))}
        </div>
      </PageToolbar>
      <p className="max-w-prose leading-relaxed text-muted-foreground">
        Your workflows and schedules with activity during this period. A completed run can still produce
        the wrong result.
      </p>
      {query.error ? (
        <Notice error={query.error} retry={() => void query.refetch()} />
      ) : !query.data ? (
        <ListSkeleton label="workflow health" />
      ) : !rows.length ? (
        <Notice>No checks or repairs recorded in the last {days} days.</Notice>
      ) : (
        <>
          <Summary rows={rows} />
          <div className="flex flex-wrap items-center justify-between gap-3">
            <div>
              <h2 className="text-base">Workflow activity</h2>
              <p className="text-sm text-muted-foreground">
                Sorted by private notices, then detected failures.
              </p>
            </div>
            <SearchInput
              className="w-full sm:max-w-64"
              placeholder="Search workflows or bots…"
              aria-label="Search workflows or bots"
              value={search}
              onChange={(event) => setSearch(event.target.value)}
            />
          </div>
          {!filtered.length ? (
            <Notice>No matching workflows.</Notice>
          ) : (
            <div className="overflow-x-auto">
              <table className="w-full whitespace-nowrap text-right text-sm tabular-nums">
                <thead className="bg-muted text-xs text-muted-foreground">
                  <tr>
                    {[
                      'Workflow',
                      'Runs',
                      'Failures',
                      'Notices',
                      'Repair attempts',
                      'Confirmed / applied',
                      'Audit mismatches',
                      'Spend',
                    ].map((title) => (
                      <th
                        key={title}
                        scope="col"
                        className="h-9 px-3 font-medium first:rounded-l-lg first:text-left last:rounded-r-lg"
                      >
                        {title}
                      </th>
                    ))}
                  </tr>
                </thead>
                <tbody>
                  {filtered.map((row) => (
                    <tr
                      key={row.workflow_id}
                      className="transition-colors duration-75 hover:bg-muted/70"
                    >
                      <th scope="row" className="max-w-72 rounded-l-lg px-3 py-2 text-left font-normal">
                        <a
                          href={href('workflows', row.workflow_id)}
                          className="flex items-center gap-1 font-medium hover:underline"
                        >
                          <span className="truncate">{row.name}</span>
                          <ArrowUpRight className="size-3.5 shrink-0" />
                        </a>
                        <div className="truncate text-xs text-muted-foreground">
                          {row.bot} · {dateTime(row.last_activity)}
                        </div>
                      </th>
                      <td className="px-3">{row.runs}</td>
                      <td className="px-3">{row.failures}</td>
                      <td className="px-3 font-medium">{row.notices}</td>
                      <td className="px-3">{row.attempts}</td>
                      <td className="px-3">{row.applied ? `${row.verified} / ${row.applied}` : '—'}</td>
                      <td className="px-3">{row.audits ? `${row.mismatches} / ${row.audits}` : '—'}</td>
                      <td className="px-3">
                        {money(cost(row))}
                        {row.unpriced > 0 && (
                          <div className="text-xs text-muted-foreground">{row.unpriced} unpriced</div>
                        )}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </>
      )}
    </div>
  )
}
