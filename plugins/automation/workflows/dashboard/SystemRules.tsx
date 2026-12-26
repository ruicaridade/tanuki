import { ChevronRight, LockKeyhole } from 'lucide-react'
import { Portrait } from '@/ui/Portrait'
import { RowGroup, RowMeta } from '@/ui/Rows'
import { dateTime, label, type Workflow, type Workspace } from './api'
import { systemRule } from './extensions'
import { WorkflowStatus } from './WorkflowStatus'

type Props = { workspace: Workspace; workflows: Workflow[]; allRules: Workflow[]; expanded?: boolean }

export const SystemRules = ({ workspace, workflows, allRules, expanded }: Props) =>
  workspace.bots.map((bot) => {
    const rules = workflows.filter((workflow) => workflow.bot_id === bot.id)
    if (!rules.length) {
      return null
    }
    const total = allRules.filter((workflow) => workflow.bot_id === bot.id).length
    return (
      <RowGroup
        key={bot.id}
        icon={<Portrait bot={bot} size={18} />}
        title={bot.display_name}
        count={rules.length < total ? `${rules.length} of ${total}` : total}
        action={
          <span className="flex items-center gap-1.5 text-xs text-muted-foreground">
            <LockKeyhole className="size-3" />
            Read only
          </span>
        }
      >
        {rules.map((workflow) => {
          const { subscription } = workflow
          const rule = systemRule(subscription)
          const plugin =
            workspace.triggers.find((item) => item.event_type === subscription.event_type)?.plugin ??
            subscription.event_type.split('.')[0] ??
            ''
          return (
            <details key={subscription.id} open={expanded} className="group/rule px-0!">
              <summary className="flex min-h-11 cursor-default items-center gap-3 rounded-lg px-3 text-sm transition-colors duration-75 hover:bg-muted/70 focus-visible:-outline-offset-2 [&::-webkit-details-marker]:hidden">
                <rule.icon className="size-4 shrink-0 text-muted-foreground" />
                <span className="shrink-0 font-medium max-sm:min-w-0 max-sm:flex-1 max-sm:truncate">
                  {rule.title}
                </span>
                <span className="min-w-0 flex-1 truncate text-muted-foreground max-sm:hidden">
                  {rule.description}
                </span>
                <RowMeta className="max-sm:hidden">{label(plugin)}</RowMeta>
                <WorkflowStatus workflow={workflow} workspace={workspace} bot={bot} />
                <ChevronRight className="size-3.5 shrink-0 text-muted-foreground transition-transform group-open/rule:rotate-90" />
              </summary>
              <div className="grid max-w-prose gap-2 px-3 pt-2 pb-5 leading-relaxed sm:pl-10">
                <p className="sm:hidden">{rule.description}</p>
                <p>
                  {subscription.instruction ??
                    `${bot.display_name} uses its profile and skills to decide how to respond.`}{' '}
                  {subscription.delivery === 'origin' && 'Any reply goes back to the same conversation.'}
                </p>
                <p className="text-xs text-muted-foreground">
                  Managed by {label(plugin)} · Added {dateTime(subscription.created_at)}
                </p>
              </div>
            </details>
          )
        })}
      </RowGroup>
    )
  })
