import { queryOptions } from '@tanstack/react-query'
import { request } from '../api'

export type Status = { bot: string; text: string; private: boolean; updated_at: string }

export const statusesQuery = queryOptions({
  queryKey: ['statuses'],
  queryFn: () => request<Status[]>('/statuses'),
  refetchInterval: 15000,
  structuralSharing: false,
})
