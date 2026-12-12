import { Badge } from '@/components/ui/badge'
import type { Bot, Workflow, Workspace } from '../api'
import { statusOf } from './workflow'

type Props = { workflow: Workflow; workspace: Workspace; bot: Bot }

export const WorkflowStatus = ({ workflow, workspace, bot }: Props) => {
  const status = statusOf(workflow, workspace, bot)
  return (
    <Badge
      variant="secondary"
      className={
        status === 'Active'
          ? 'ml-auto bg-success/10 text-success before:size-1.5 before:rounded-full before:bg-current'
          : 'ml-auto'
      }
    >
      {status}
    </Badge>
  )
}
