import {
  botPath,
  editable,
  label,
  request,
  type Bot,
  type Condition,
  type Workflow,
  type Workspace,
} from '../api'
export const schedule = 'schedules.trigger.fired'
export const defaultPositions = [0, 80, 400, 0, 800, 80]
export const titleOf = (workflow: Workflow) =>
  workflow.layout?.title ??
  workflow.subscription.instruction?.slice(0, 64) ??
  label(workflow.subscription.event_type)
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
export type Draft = {
  title: string
  botId: string
  trigger: string
  instruction: string
  conditions: Condition[]
  inConversation: boolean
  output: string
  notification: string
  cron: string
  zone: string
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
  return {
    title: workflow ? titleOf(workflow) : 'Untitled workflow',
    botId: workflow?.bot_id ?? options.find((bot) => !bot.builtin)?.id ?? options[0]?.id ?? '',
    trigger,
    instruction: sub?.instruction ?? '',
    conditions: trigger === schedule ? [] : conditions,
    inConversation: sub?.filter.in_conversation ?? false,
    output: workflow?.layout?.destination
      ? 'notification'
      : (sub?.delivery ?? (trigger === schedule ? 'notification' : 'none')),
    notification: workflow?.layout?.destination ?? '',
    cron: valueOf(conditions, 'cron', '0 8 * * *'),
    zone: valueOf(conditions, 'timezone', sub ? 'UTC' : timezone),
  }
}
export const serialize = (draft: Draft, positions: number[], workflow?: Workflow) => {
  const scheduled = draft.trigger === schedule
  const conditions = scheduled
    ? [
        { field: 'cron', operator: 'equals', value: draft.cron },
        { field: 'timezone', operator: 'equals', value: draft.zone },
      ]
    : draft.conditions
  return {
    title: draft.title.trim(),
    positions,
    destination:
      draft.output === 'notification' ? draft.notification.trim() || draft.title.trim() : null,
    replaces: workflow?.subscription.id,
    subscription: {
      event_type: draft.trigger,
      instruction: draft.instruction.trim(),
      delivery: draft.output === 'origin' ? 'origin' : 'none',
      filter: { conditions, in_conversation: !scheduled && draft.inConversation },
      expires_at: workflow?.subscription.expires_at ?? null,
    },
  }
}
