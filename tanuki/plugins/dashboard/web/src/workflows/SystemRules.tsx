import { ChevronDown, LockKeyhole } from 'lucide-react'
import { Card } from '@/components/ui/card'
import { Portrait } from '@/ui/Portrait'
import { dateTime, label, type Workflow, type Workspace } from '../api'
import { systemRule } from '../extensions/systemRules'
import { WorkflowStatus } from './WorkflowStatus'

type Props = { workspace: Workspace; workflows: Workflow[]; allRules: Workflow[]; expanded?: boolean }

export const SystemRules = ({ workspace, workflows, allRules, expanded }: Props) => (
  <div className="grid gap-5">
    {workspace.bots.map((bot) => {
      const rules = workflows.filter((workflow) => workflow.bot_id === bot.id)
      if (!rules.length) {
        return null
      }
      const total = allRules.filter((workflow) => workflow.bot_id === bot.id).length
      return (
        <Card key={bot.id} className="gap-0 overflow-hidden py-0 shadow-xs">
          <header className="flex items-center gap-3 border-b bg-muted/50 px-4 py-3 sm:px-5">
            <Portrait bot={bot} size={36} />
            <div className="min-w-0">
              <h2 className="truncate text-base">{bot.display_name}</h2>
              <p className="text-xs text-muted-foreground">
                {rules.length < total && `${rules.length} of `}
                {total} {total === 1 ? 'rule' : 'rules'}
              </p>
            </div>
            <span className="ml-auto flex shrink-0 items-center gap-1.5 text-xs text-muted-foreground">
              <LockKeyhole size={13} /> Read only
            </span>
          </header>
          <div className="divide-y">
            {rules.map((workflow) => {
              const { subscription } = workflow
              const rule = systemRule(subscription)
              const plugin =
                workspace.triggers.find((item) => item.event_type === subscription.event_type)?.plugin ??
                subscription.event_type.split('.')[0] ??
                ''
              return (
                <details key={subscription.id} open={expanded} className="group">
                  <summary className="flex list-none items-center gap-3 px-4 py-4 hover:bg-muted/50 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-ring sm:px-5 [&::-webkit-details-marker]:hidden">
                    <span className="hidden size-9 shrink-0 items-center justify-center rounded-lg bg-muted text-muted-foreground sm:flex">
                      <rule.icon size={17} />
                    </span>
                    <span className="min-w-0 flex-1">
                      <span className="flex flex-wrap items-baseline gap-x-2 text-sm font-medium">
                        {rule.title}
                        <span className="text-xs font-normal text-muted-foreground">
                          {label(plugin)}
                        </span>
                      </span>
                      <span className="mt-0.5 block text-sm text-muted-foreground">
                        {rule.description}
                      </span>
                    </span>
                    <WorkflowStatus workflow={workflow} workspace={workspace} bot={bot} />
                    <ChevronDown className="size-4 shrink-0 text-muted-foreground transition-transform group-open:rotate-180" />
                  </summary>
                  <div className="grid gap-2 px-4 pb-4 text-sm leading-relaxed sm:pr-12 sm:pl-17">
                    <p>
                      {subscription.instruction ??
                        `${bot.display_name} uses its profile and skills to decide how to respond.`}{' '}
                      {subscription.delivery === 'origin' &&
                        'Any reply goes back to the same conversation.'}
                    </p>
                    <p className="text-xs text-muted-foreground">
                      Managed by {label(plugin)} · Added {dateTime(subscription.created_at)}
                    </p>
                  </div>
                </details>
              )
            })}
          </div>
        </Card>
      )
    })}
  </div>
)
