import { useQuery } from '@tanstack/react-query'
import { approvalsQuery } from '../approvals'

export const ApprovalCount = () => {
  const count = useQuery(approvalsQuery).data?.length
  return (
    !!count && (
      <span className="text-xs text-foreground tabular-nums">
        {count}
        <span className="sr-only"> waiting for approval</span>
      </span>
    )
  )
}
