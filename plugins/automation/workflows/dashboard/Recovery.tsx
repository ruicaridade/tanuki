import { useQuery, useMutation, useQueryClient } from '@tanstack/react-query'
import { dateTime, request, type Workflow } from './api'

type Review = {
  workflow_id: string
  status: string
  failed_runs: number
  outage_notified: boolean
  missed: string[]
  reason?: string
  approval_id?: string
  proposal?: unknown
  attempts: number
  cost_usd: string
  events: { event_id: string; event_type: string; occurred_at: string }[]
}

const states: Record<string, string> = {
  'workflows.verification.requested': 'Verification queued',
  'workflows.probe.requested': 'Testing decision',
  'workflows.repair.requested': 'Repair requested',
  'workflows.repair.proposed': 'Reviewing proposal',
  'workflows.simulation.completed': 'Checking results',
  'workflows.repair.applied': 'Repair applied · outcome unconfirmed',
  'workflows.expectations.requested': 'Deriving acceptance cases',
  'workflows.scenario.requested': 'Testing the requested outcome',
  'workflows.outage.updated': 'Service recovered',
  'workflows.failure.detected': 'Failure recorded',
  'workflows.verification.inconclusive': 'Verification inconclusive',
  'workflows.maintenance.checked': 'Maintenance checks passed',
  'workflows.activation.completed': 'Activated · awaiting a run',
  'workflows.run.completed': 'Run completed',
  'workflows.approval.requested': 'Review proposed changes',
  'workflows.repair.approved': 'Applying approved changes',
  'workflows.repair.deferred': 'Waiting for the next scheduled run',
  'workflows.repair.verified': 'Repair verified against a live outcome',
  'workflows.repair.exhausted': 'Repair limit reached',
}

export const useRecovery = (enabled: boolean, id?: string) =>
  useQuery({
    enabled: enabled && !!id,
    queryKey: ['workflow-recovery', id],
    queryFn: () => request<Review | null>('/plugins/maintenance/' + id + '/recovery'),
    refetchInterval: (query) => {
      if (query.state.data?.failed_runs) {
        return 15000
      }
      const status = query.state.data?.status
      return status &&
        ![
          'workflows.maintenance.checked',
          'workflows.outage.updated',
          'workflows.repair.verified',
          'workflows.failure.detected',
          'workflows.run.completed',
          'workflows.verification.inconclusive',
          'workflows.repair.exhausted',
        ].includes(status)
        ? 5000
        : false
    },
  })

export const Recovery = ({ review, workflow }: { review?: Review | null; workflow: Workflow }) => {
  const cache = useQueryClient()
  const approve = useMutation({
    mutationFn: (url: string) => request(url, 'POST'),
    onSuccess: async () => {
      await cache.invalidateQueries({ queryKey: ['workflow-recovery'] })
      await cache.invalidateQueries({ queryKey: ['workflows'] })
    },
  })
  if (!review) {
    return workflow.draft ? <p className="border-b bg-muted px-5 py-2 text-sm">Draft</p> : null
  }
  const probes = review.events.filter((entry) =>
    ['workflows.probe.requested', 'workflows.scenario.requested'].includes(entry.event_type),
  )
  const replaced = workflow.subscription.id !== review.workflow_id
  return (
    <details className="max-h-56 overflow-auto border-b bg-muted/30 px-5 py-2 text-sm">
      <summary className="cursor-pointer">
        {replaced && 'Revision active · '}
        {review.failed_runs > 0
          ? `${review.failed_runs} failed ${review.failed_runs === 1 ? 'run' : 'runs'} · ${review.outage_notified ? 'Creator notified' : 'Waiting for recovery'}`
          : (states[review.status] ?? review.status)}{' '}
        · {review.attempts} repair {review.attempts === 1 ? 'turn' : 'turns'} · {probes.length}{' '}
        {probes.length === 1 ? 'probe' : 'probes'}
      </summary>
      <p className="mt-2 text-muted-foreground">Estimated cost ${Number(review.cost_usd).toFixed(4)}</p>
      {review.approval_id && (
        <div className="my-2">
          <p>{review.reason}</p>
          <pre className="whitespace-pre-wrap break-all text-xs">
            {JSON.stringify(review.proposal, null, 2)}
          </pre>
          <button
            type="button"
            className="underline"
            disabled={approve.isPending}
            onClick={() =>
              approve.mutate(
                '/plugins/maintenance/' +
                  review.workflow_id +
                  '/recovery/' +
                  review.approval_id +
                  '/approve',
              )
            }
          >
            Approve this revision
          </button>
          {approve.isError && <p role="alert">{approve.error.message}</p>}
        </div>
      )}
      {review.missed.length > 0 && (
        <div className="my-2">
          <strong>Missed or unconfirmed runs · no automatic resend</strong>
          {review.missed.map((item) => (
            <p key={item} className="break-all">
              {item}
            </p>
          ))}
        </div>
      )}
      <ol className="mt-2 space-y-1">
        {review.events.map((entry) => (
          <li key={entry.event_id} className="flex flex-wrap justify-between gap-x-3">
            <code>{entry.event_type}</code>
            <time dateTime={entry.occurred_at}>{dateTime(entry.occurred_at)}</time>
          </li>
        ))}
      </ol>
    </details>
  )
}
