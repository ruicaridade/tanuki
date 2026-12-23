import type { Bot } from '@tanuki/dashboard'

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
  maintenance: boolean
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
type Position = { id: string; x: number; y: number }
export type ConnectionCondition = {
  operator:
    | 'equals'
    | 'not_equals'
    | 'contains'
    | 'starts_with'
    | 'greater_than'
    | 'less_than'
    | 'at_least'
    | 'at_most'
    | 'exists'
    | 'missing'
    | 'otherwise'
  field?: string | null
  value?: string | number | boolean | null
}
type ConnectedStep = Position & {
  inputs: string[]
  input_conditions?: Record<string, ConnectionCondition>
}
export type AgentStep = ConnectedStep & {
  kind: 'agent'
  bot_id: string
  instruction: string
}
export type CodeStep = ConnectedStep & {
  kind: 'code'
  language: string
  policy: NonNullable<Capabilities['workflow_code']>
  source: string
}
export type OutputStep = ConnectedStep & {
  kind: 'output'
  delivery: 'activity' | 'notification' | 'origin' | 'plugin'
  plugin?: string
  target?: string
  title: string
}
export type WorkflowStep =
  (Position & { kind: 'trigger'; text?: string | null }) | AgentStep | OutputStep | CodeStep
export type Draft = {
  title: string
  trigger: string
  conditions: Condition[]
  inConversation: boolean
  runAt?: string
  owner: string
  cron: string
  zone: string
  steps: WorkflowStep[]
}

export type TriggerProps = {
  trigger?: Capabilities['triggers'][number]
  bot?: Bot
  draft: Draft
  update: (changes: Partial<Draft>) => void
}

declare module '@tanuki/dashboard' {
  interface SlotMap {
    'workflows.trigger.editor': TriggerProps
    'workflows.output.editor': {
      step: OutputStep
      bot?: Bot
      update: (changes: Partial<Pick<OutputStep, 'target' | 'title'>>) => void
    }
    'workflows.run.actions': { bot: Bot }
  }
}
