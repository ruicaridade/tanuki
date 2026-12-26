import { Clock, Play, Trash2, Zap } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { href } from '@/navigation'
import { Portrait } from '@/ui/Portrait'
import { RowMeta, rowLayout } from '@/ui/Rows'
import { cn } from '@/lib/utils'
import { label, type Bot, type Workflow, type Workspace } from './api'
import { triggerTitle } from './TriggerPicker'
import { WorkflowStatus } from './WorkflowStatus'
import { draftFor, schedule, statusOf, timing, titleOf, valueOf } from './workflow'

type Props = {
  workspace: Workspace
  workflow: Workflow
  bot: Bot
  running: boolean
  run: () => void
  remove: () => void
}

export const WorkflowRow = ({ workspace, workflow, bot, running, run, remove }: Props) => {
  const { subscription } = workflow
  const { conditions } = subscription.filter
  const scheduled = subscription.event_type === schedule
  const trigger = workspace.triggers.find((item) => item.event_type === subscription.event_type)
  const active = statusOf(workflow, workspace, bot) === 'Active'
  const title = titleOf(workflow)
  const source = trigger?.scope && trigger.plugin !== 'bot' ? label(trigger.plugin) + ' · ' : ''
  const when = scheduled
    ? valueOf(conditions, 'run_at', '') ||
      timing(valueOf(conditions, 'cron', '')).summary + ' · ' + valueOf(conditions, 'timezone', 'UTC')
    : trigger
      ? source + triggerTitle(trigger)
      : label(subscription.event_type)
  const steps = draftFor(workspace, workflow).steps.length
  const canEdit = Boolean((subscription.instruction || workflow.layout?.graph) && trigger)
  const limitation = trigger
    ? 'Uses the bot’s profile without a custom task.'
    : 'The trigger is unavailable.'
  const Icon = scheduled ? Clock : Zap
  return (
    <div
      className={cn(
        rowLayout,
        'group/row relative transition-colors duration-75',
        canEdit && 'hover:bg-muted/70 has-[a:focus-visible]:bg-muted/70',
      )}
    >
      <Icon aria-hidden className="size-4 shrink-0 text-muted-foreground" />
      <span className="flex min-w-0 flex-1 items-center gap-3 max-sm:grid max-sm:gap-0 max-sm:py-2">
        <h3 className="max-w-full shrink-0 truncate font-medium sm:max-w-3/5" title={title}>
          {canEdit ? (
            <a href={href('workflows', subscription.id)} className="after:absolute after:inset-0">
              {title}
            </a>
          ) : (
            title
          )}
        </h3>
        <span className="min-w-0 truncate text-muted-foreground max-sm:text-xs" title={when}>
          {canEdit ? when : when + ' · ' + limitation}
        </span>
      </span>
      <span className="relative flex shrink-0 items-center gap-0.5 md:opacity-0 md:transition-opacity md:duration-75 md:group-focus-within/row:opacity-100 md:group-hover/row:opacity-100 pointer-coarse:opacity-100">
        {scheduled && active && (
          <Button variant="ghost" size="xs" disabled={running} onClick={run}>
            <Play />
            <span className="max-sm:sr-only">Run now</span>
          </Button>
        )}
        <Button
          variant="ghost"
          size="icon-xs"
          className="text-muted-foreground hover:text-destructive"
          aria-label={'Delete ' + title}
          onClick={remove}
        >
          <Trash2 />
        </Button>
      </span>
      {workspace.maintenance && canEdit && (
        <RowMeta className="max-lg:hidden">
          {workflow.maintenance === 'automatic' ? 'Automatic maintenance' : 'Manual maintenance'}
        </RowMeta>
      )}
      <RowMeta className="w-13 max-md:hidden">
        {steps} {steps === 1 ? 'step' : 'steps'}
      </RowMeta>
      <span className="w-22 max-sm:w-auto max-sm:[&>*]:text-[0]">
        <WorkflowStatus workflow={workflow} workspace={workspace} bot={bot} />
      </span>
      <span title={bot.display_name} className="flex shrink-0">
        <Portrait bot={bot} size={20} />
      </span>
    </div>
  )
}
