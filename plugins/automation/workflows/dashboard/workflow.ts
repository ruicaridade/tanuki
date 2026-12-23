import type { Draft } from './sdk'
export type { Draft } from './sdk'
import {
  botPath,
  editable,
  WorkflowOrigin,
  label,
  request,
  type Bot,
  type AgentStep,
  type CodeStep,
  type WorkflowStep,
  type Condition,
  type Workflow,
  type Workspace,
} from './api'
import { systemRule } from './extensions'

export const matchesPolicy = (step: CodeStep, policy: Workspace['workflow_code']) =>
  step.policy.isolation === policy?.isolation &&
  step.policy.network === policy.network &&
  step.policy.timeout_seconds === policy.timeout_seconds

export const statusOf = (workflow: Workflow, workspace: Workspace, bot: Bot) => {
  if (workflow.draft) {
    return 'Draft'
  }
  const { event_type, expires_at } = workflow.subscription
  const trigger = workspace.triggers.find((option) => option.event_type === event_type)
  if (!trigger) {
    return 'Trigger unavailable'
  }
  if (expires_at && Date.parse(expires_at) <= Date.now()) {
    return 'Expired'
  }
  const instant = valueOf(workflow.subscription.filter.conditions, 'run_at', '')
  if (instant && Date.parse(instant) <= Date.now()) {
    return 'Past due time'
  }
  const steps = workflow.layout?.graph?.steps ?? []
  if (
    workspace.user.admin &&
    steps.some((step) => step.kind === 'code' && !matchesPolicy(step, workspace.workflow_code))
  ) {
    return workspace.workflow_code ? 'Review sandbox' : 'Code unavailable'
  }
  if (
    workspace.workflow_code &&
    steps.some(
      (step) =>
        step.kind === 'code' && !workspace.runners.some((runner) => runner.language === step.language),
    )
  ) {
    return 'Language unavailable'
  }
  for (const step of steps) {
    if (step.kind === 'output' && step.delivery === 'plugin' && step.plugin) {
      const action = workspace.actions[step.plugin]
      if (!action) {
        return 'Output unavailable'
      }
      if (action.requires_connection && !bot.connections.includes(step.plugin)) {
        return 'Needs connection'
      }
    }
  }
  return trigger.requires_connection && !bot.connections.includes(trigger.plugin)
    ? 'Needs connection'
    : 'Active'
}

export const schedule = 'schedules.trigger.fired'
export const defaultPositions = [0, 80, 400, 0, 800, 80]
export const titleOf = (workflow: Workflow) =>
  workflow.subscription.origin === WorkflowOrigin.System
    ? systemRule(workflow.subscription).title
    : (workflow.layout?.title ??
      workflow.subscription.instruction?.slice(0, 64) ??
      label(workflow.subscription.event_type))
export const run = (bot: Bot, id: string) =>
  request<{ event_id: string }>('/plugins/schedules' + botPath(bot) + '/' + id + '/runs', 'POST')
export const days = ['Sunday', 'Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday']
export const timezone = Intl.DateTimeFormat().resolvedOptions().timeZone || 'UTC'
export const valueOf = (conditions: Condition[], field: string, fallback: string) =>
  String(conditions.find((condition) => condition.field === field)?.value ?? fallback)
export const timing = (cron: string) => {
  const match = /^(\d{1,2}) (\d{1,2}) \* \* (\*|1-5|[0-6])$/.exec(cron)
  const [, minute = '0', hour = '8', day = '*'] = match ?? []
  const time = hour.padStart(2, '0') + ':' + minute.padStart(2, '0')
  const frequency = !match ? 'Custom' : day === '*' ? 'Daily' : day === '1-5' ? 'Weekdays' : 'Weekly'
  return {
    time,
    day,
    frequency,
    summary: match
      ? (frequency === 'Weekly' ? 'Every ' + days[Number(day)] : frequency) + ' at ' + time
      : cron,
  }
}
export const available = (workspace: Workspace) => workspace.bots.filter(editable)
export const draftFor = (workspace: Workspace, workflow?: Workflow): Draft => {
  const sub = workflow?.subscription
  const conditions = sub?.filter.conditions ?? []
  const options = available(workspace)
  const trigger =
    sub?.event_type ??
    workspace.triggers.find((t) => t.event_type === schedule)?.event_type ??
    workspace.triggers[0]?.event_type ??
    ''
  const positions = workflow?.layout?.positions ?? defaultPositions
  const position = (i: number) => ({ x: positions[i * 2] ?? 0, y: positions[i * 2 + 1] ?? 0 })
  const notification = workflow?.layout?.destination
  return {
    title: workflow ? titleOf(workflow) : 'Untitled workflow',
    trigger,
    conditions: trigger === schedule ? [] : conditions,
    inConversation: sub?.filter.in_conversation ?? false,
    owner: workflow?.bot_id ?? options.find((bot) => !bot.builtin)?.id ?? options[0]?.id ?? '',
    runAt: valueOf(conditions, 'run_at', '') || undefined,
    cron: valueOf(conditions, 'cron', '0 8 * * *'),
    zone: valueOf(conditions, 'timezone', sub ? 'UTC' : timezone),
    steps: workflow?.layout?.graph?.steps ?? [
      { id: 'trigger', kind: 'trigger', ...position(0) },
      {
        id: 'agent',
        kind: 'agent',
        inputs: ['trigger'],
        bot_id: workflow?.bot_id ?? options.find((bot) => !bot.builtin)?.id ?? options[0]?.id ?? '',
        instruction: sub?.instruction ?? '',
        ...position(1),
      },
      {
        id: 'output',
        kind: 'output',
        inputs: ['agent'],
        delivery:
          notification || (!sub && trigger === schedule)
            ? 'notification'
            : sub?.delivery === 'origin'
              ? 'origin'
              : 'activity',
        title: notification ?? '',
        ...position(2),
      },
    ],
  }
}
export const roots = (steps: WorkflowStep[]) => {
  const trigger = steps.find((step) => step.kind === 'trigger')
  return steps.filter(
    (step): step is AgentStep => step.kind === 'agent' && step.inputs.includes(trigger?.id ?? ''),
  )
}
export const serialize = (
  draft: Draft,
  primary: AgentStep | undefined,
  workflow: Workflow | undefined,
  unchanged: boolean,
) => {
  if (unchanged && workflow) {
    const { id, event_type, instruction, delivery, filter, expires_at } = workflow.subscription
    return {
      title: draft.title.trim(),
      ...workflow.layout,
      replaces: id,
      subscription: { event_type, instruction, delivery, filter, expires_at },
    }
  }
  const scheduled = draft.trigger === schedule
  const conditions = scheduled
    ? draft.runAt !== undefined
      ? [{ field: 'run_at', operator: 'equals', value: draft.runAt }]
      : [
          { field: 'cron', operator: 'equals', value: draft.cron },
          { field: 'timezone', operator: 'equals', value: draft.zone },
        ]
    : draft.conditions
  return {
    title: draft.title.trim(),
    graph: { steps: draft.steps },
    replaces: workflow?.subscription.id,
    subscription: {
      event_type: draft.trigger,
      instruction: primary?.instruction.trim() ?? null,
      delivery: draft.steps.some((step) => step.kind === 'output' && step.delivery === 'origin')
        ? 'origin'
        : 'none',
      filter: { conditions, in_conversation: !scheduled && draft.inConversation },
      expires_at: workflow?.subscription.expires_at ?? null,
    },
  }
}
