import { queryOptions } from '@tanstack/react-query'
import { request } from './api'

export type Approval = {
  id: string
  tool: string
  arguments: string
  expires_at: string
  may_allow: boolean
}
export type WaitingApproval = {
  bot: string
  bot_display_name: string
  request_id: string
  approval: Approval | null
}

export const approvalsKey = ['approvals']
export const approvalsQuery = queryOptions({
  queryKey: [...approvalsKey, 'all'],
  queryFn: () => request<WaitingApproval[]>('/approvals'),
  refetchInterval: 15000,
})
