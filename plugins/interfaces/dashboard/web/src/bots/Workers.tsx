import { useMutation, useQuery } from '@tanstack/react-query'
import { request } from '../api'
import { Button } from '@/components/ui/button'
import { Badge } from '@/components/ui/badge'
import { Notice } from '../ui/Notice'

type Worker = {
  worker: string
  models: string[]
  placement: { environment: string; workspace: string; offline: boolean }
  execution: string | null
  state: 'ready' | 'draining' | 'revoked'
  online: boolean
}

export const Workers = ({ runtime }: { runtime: string }) => {
  const url = '/plugins/' + encodeURIComponent(runtime) + '/workers'
  const workers = useQuery({
    queryKey: ['workers', runtime],
    queryFn: () => request<Worker[]>(url),
    refetchInterval: 10000,
  })
  const action = useMutation({
    mutationFn: ({ worker, state }: Pick<Worker, 'worker' | 'state'>) =>
      request<void>(url + '/' + worker, 'PATCH', { state }),
    onSuccess: () => void workers.refetch(),
  })
  return (
    <section className="grid gap-3 border-t pt-5">
      <h3 className="font-semibold">Workers · {runtime}</h3>
      {workers.isPending && <span>Checking workers…</span>}
      {workers.error && <Notice error={workers.error} />}
      {action.error && <Notice error={action.error} />}
      {workers.data?.length === 0 && (
        <p className="text-muted-foreground">No workers have registered since startup.</p>
      )}
      {workers.data?.map((row) => (
        <div
          key={row.worker}
          className="flex items-center justify-between flex-wrap gap-3 rounded-lg border p-3 text-sm"
        >
          <div className="grid gap-1">
            <div className="flex gap-2 items-center">
              <code title={row.worker}>{row.worker.slice(0, 8)}</code>
              <Badge variant="secondary">
                {row.state !== 'ready'
                  ? row.state
                  : !row.online
                    ? 'offline'
                    : row.execution
                      ? 'busy'
                      : 'available'}
              </Badge>
              {row.execution && <span title={row.execution}>Turn {row.execution.slice(0, 8)}</span>}
            </div>
            <span>{row.models.join(', ')}</span>
            <span className="text-muted-foreground">
              {row.placement.environment} · {row.placement.workspace}
              {row.placement.offline && ' · offline commands'}
            </span>
          </div>
          {row.state !== 'revoked' && (
            <div className="flex gap-1">
              <Button
                type="button"
                size="sm"
                variant="outline"
                disabled={action.isPending}
                onClick={() =>
                  action.mutate({
                    worker: row.worker,
                    state: row.state === 'ready' ? 'draining' : 'ready',
                  })
                }
              >
                {row.state === 'ready' ? 'Drain' : 'Resume'}
              </Button>
              <Button
                type="button"
                size="sm"
                variant="ghost"
                disabled={action.isPending}
                onClick={() => {
                  if (
                    window.confirm(
                      'Revoke this worker registration and stop its current turn? Rotate the pool secret to block future registrations.',
                    )
                  ) {
                    action.mutate({ worker: row.worker, state: 'revoked' })
                  }
                }}
              >
                Revoke
              </Button>
            </div>
          )}
        </div>
      ))}
    </section>
  )
}
