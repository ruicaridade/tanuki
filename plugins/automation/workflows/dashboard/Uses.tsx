import { ListSkeleton } from '@/ui/Loading'
import { Notice } from '@/ui/Notice'
import { Badge } from '@/components/ui/badge'
import { ArrowUpRight } from 'lucide-react'
import { href } from '@/navigation'
import { extensionFor } from '@/extensions/registry'
import type { ConnectionProps } from '@/extensions/types'
import { useWorkflows, WorkflowOrigin } from './api'
import { titleOf } from './workflow'
export default function Uses({ workspace, connection }: ConnectionProps) {
  const flows = useWorkflows(true)
  const ids = new Set(
    workspace.bots.filter((bot) => connection.bots.includes(bot.name)).map((bot) => bot.id),
  )
  const match = extensionFor(workspace, connection.plugin)?.workflow?.matches
  const matches = flows.data?.filter((flow) => {
    if (match) {
      return match(flow, connection.name)
    }
    return (
      ids.has(flow.bot_id) &&
      (flow.subscription.event_type.startsWith(connection.plugin + '.') ||
        flow.layout?.graph?.steps.some(
          (step) =>
            step.kind === 'output' && step.delivery === 'plugin' && step.plugin === connection.plugin,
        ))
    )
  })
  return (
    <section className="grid gap-3">
      <h3 className="font-semibold">Workflow triggers and outputs</h3>
      <p className="text-xs text-muted-foreground">
        {match
          ? 'Only workflows that name this workspace are shown.'
          : 'Agents can also use this connection while running other tasks.'}
      </p>
      {!matches ? (
        flows.error ? (
          <Notice error={flows.error} retry={() => void flows.refetch()} />
        ) : (
          <ListSkeleton label="workflows" count={1} />
        )
      ) : matches.length ? (
        matches.map((flow) => (
          <a
            key={flow.subscription.id}
            className="flex items-center gap-3 rounded-lg border p-3 text-sm hover:bg-muted"
            href={href('workflows', flow.subscription.id)}
          >
            <span className="truncate">
              {workspace.bots.find((bot) => bot.id === flow.bot_id)?.display_name} · {titleOf(flow)}
            </span>
            {flow.subscription.origin === WorkflowOrigin.System && (
              <Badge variant="secondary">System · Read only</Badge>
            )}
            {flow.draft && <Badge variant="secondary">Draft</Badge>}
            <ArrowUpRight className="ml-auto size-4" />
          </a>
        ))
      ) : (
        <p className="text-sm text-muted-foreground">No matching workflows.</p>
      )}
    </section>
  )
}
