export * from '@/api'
import { request, base, keys as commonKeys, type Workspace as BaseWorkspace } from '@/api'
import { useQuery } from '@tanstack/react-query'
export const keys = { ...commonKeys, workflows: ['workflows'] }
export type Workspace = BaseWorkspace & Capabilities
export type Capabilities = {
  destinations: Record<string, string>
  actions: Record<
    string,
    {
      label: string | null
      title_label: string | null
      requires_connection: boolean
      returns_result: boolean
    }
  >
  runners: { language: string; label: string; template: string }[]
  workflow_code: {
    isolation: 'isolated' | 'local'
    network: boolean
    timeout_seconds: number
  } | null
  triggers: {
    plugin: string
    event_type: string
    fields: string[]
    scope: 'bot' | 'personal' | 'workspace' | null
    boolean_fields: string[]
    reply: boolean
    reply_result: boolean
    requires_connection: boolean
    external_delivery: boolean
  }[]
}
export type Condition = { field: string; operator: string; value: string | boolean | null }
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
type Position = { id: string; x: number; y: number }
export type AgentStep = Position & {
  kind: 'agent'
  bot_id: string
  instruction: string
  inputs: string[]
}
export type CodeStep = Position & {
  kind: 'code'
  language: string
  policy: NonNullable<Workspace['workflow_code']>
  source: string
  inputs: string[]
}
export type OutputStep = Position & {
  kind: 'output'
  delivery: 'activity' | 'notification' | 'origin' | 'plugin'
  plugin?: string
  target?: string
  title: string
  inputs: string[]
}
export type WorkflowStep = (Position & { kind: 'trigger' }) | AgentStep | OutputStep | CodeStep
export type Workflow = {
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
export const useWorkflows = (enabled: boolean) =>
  useQuery({
    enabled,
    queryKey: keys.workflows,
    meta: { dependsOnConnections: true },
    queryFn: () => request<Workflow[]>(base + '/workflows'),
  })
