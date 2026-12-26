import { ListSkeleton } from '@/ui/Loading'
import { SettingsCard, SettingsSection } from '@/ui/Settings'
import { Notice } from '@/ui/Notice'
import { Badge } from '@/components/ui/badge'
import { ChevronRight } from 'lucide-react'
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
    <SettingsSection
      title="Workflow triggers and outputs"
      description={
        match
          ? 'Only workflows that name this workspace are shown.'
          : 'Agents can also use this connection while running other tasks.'
      }
    >
      {!matches ? (
        flows.error ? (
          <Notice error={flows.error} retry={() => void flows.refetch()} />
        ) : (
          <ListSkeleton label="workflows" count={1} />
        )
      ) : matches.length ? (
        <SettingsCard className="overflow-hidden">
          {matches.map((flow) => (
            <a
              key={flow.subscription.id}
              className="flex min-h-11 items-center gap-3 px-4 text-sm transition-colors duration-75 hover:bg-muted/70 focus-visible:-outline-offset-2"
              href={href('workflows', flow.subscription.id)}
            >
              <span className="truncate font-medium">{titleOf(flow)}</span>
              <span className="truncate text-muted-foreground">
                {workspace.bots.find((bot) => bot.id === flow.bot_id)?.display_name}
              </span>
              {flow.subscription.origin === WorkflowOrigin.System && (
                <Badge variant="secondary">System · Read only</Badge>
              )}
              {flow.draft && <Badge variant="secondary">Draft</Badge>}
              <ChevronRight className="ml-auto size-3.5 shrink-0 text-muted-foreground" />
            </a>
          ))}
        </SettingsCard>
      ) : (
        <p className="text-sm text-muted-foreground">No matching workflows.</p>
      )}
    </SettingsSection>
  )
}
