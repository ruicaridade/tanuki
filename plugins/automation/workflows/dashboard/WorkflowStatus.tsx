import type { Bot, Workflow, Workspace } from './api'
import { statusOf } from './workflow'

type Props = { workflow: Workflow; workspace: Workspace; bot: Bot }

export const WorkflowStatus = ({ workflow, workspace, bot }: Props) => {
  const status = statusOf(workflow, workspace, bot)
  return (
    <span
      data-active={status === 'Active'}
      className="inline-flex shrink-0 items-center gap-1.5 text-xs whitespace-nowrap text-muted-foreground before:size-2 before:rounded-full before:border-[1.5px] before:border-current data-[active=true]:before:border-success data-[active=true]:before:bg-success"
    >
      {status}
    </span>
  )
}
