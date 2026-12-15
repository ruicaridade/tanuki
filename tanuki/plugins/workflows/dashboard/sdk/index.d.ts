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
export type AgentStep = Position & {
  kind: 'agent'
  bot_id: string
  instruction: string
  inputs: string[]
}
export type CodeStep = Position & {
  kind: 'code'
  language: string
  policy: NonNullable<Capabilities['workflow_code']>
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
export type Draft = {
  title: string
  trigger: string
  conditions: Condition[]
  inConversation: boolean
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
