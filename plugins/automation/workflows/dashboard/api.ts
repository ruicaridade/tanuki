import type { Capabilities, Condition, WorkflowStep } from './sdk'
export * from '@/api'
import { client, request, base, keys as commonKeys, type Workspace as BaseWorkspace } from '@/api'
import { queryOptions, useQuery } from '@tanstack/react-query'
export const keys = { ...commonKeys, workflows: ['workflows'] }
export type Workspace = BaseWorkspace & Capabilities
export type {
  Capabilities,
  Condition,
  ConnectionCondition,
  AgentStep,
  CodeStep,
  OutputStep,
  WorkflowStep,
} from './sdk'
export enum WorkflowOrigin {
  User = 'user',
  Bot = 'bot',
  System = 'system',
}
export type Subscription = {
  origin: WorkflowOrigin
  id: string
  event_type: string
  instruction: string | null
  filter: { conditions: Condition[]; in_conversation: boolean }
  delivery: string
  expires_at: string | null
  created_at: string
}
export type Workflow = {
  maintenance: 'manual' | 'automatic'
  maintenance_goal: string | null
  revision_id: string | null
  draft: boolean
  bot_id: string
  subscription: Subscription
  layout: {
    graph: { steps: WorkflowStep[] } | null
    title: string
    positions: number[]
    destination: string | null
  } | null
}
const capabilitiesQuery = queryOptions({
  queryKey: ['workflows', 'capabilities'],
  queryFn: () => request<Capabilities>(base + '/workflows/capabilities'),
})
export const useCapabilities = () => useQuery(capabilitiesQuery)
const workflowsQuery = queryOptions({
  queryKey: keys.workflows,
  meta: { dependsOnConnections: true },
  queryFn: () => request<Workflow[]>(base + '/workflows'),
})
export const useWorkflows = (enabled: boolean) => useQuery({ ...workflowsQuery, enabled })
export const prefetchWorkflows = (item?: string) =>
  Promise.all([
    client.prefetchQuery(capabilitiesQuery),
    item === 'new' ? undefined : client.prefetchQuery(workflowsQuery),
  ])
