import type { ConnectionCondition, WorkflowStep, Workspace } from './api'
import { roots, schedule, type Draft } from './workflow'

export const hasResult = (step: WorkflowStep, draft: Draft, workspace: Workspace) => {
  if (step.kind !== 'output') {
    return true
  }
  if (step.delivery === 'plugin') {
    return workspace.actions[step.plugin ?? '']?.returns_result ?? false
  }
  if (step.delivery === 'origin') {
    return workspace.triggers.some((t) => t.event_type === draft.trigger && t.reply_result)
  }
  return true
}

export type StepKind = Exclude<WorkflowStep['kind'], 'trigger'>
export type Placement = {
  parent?: WorkflowStep
  child?: WorkflowStep
  position?: Pick<WorkflowStep, 'x' | 'y'>
}

const canBranchFromTrigger = (draft: Draft, workspace: Workspace) =>
  draft.trigger === schedule ||
  workspace.triggers.some((t) => t.event_type === draft.trigger && t.scope) ||
  !roots(draft.steps).length

const hasTriggerInput = (draft: Draft, inputs: string[]) =>
  draft.steps.some((s) => s.kind === 'trigger' && inputs.includes(s.id))

export const stepKinds = (
  draft: Draft,
  workspace: Workspace,
  { parent, child }: Placement = {},
): StepKind[] => {
  if (parent?.kind === 'trigger') {
    if (!canBranchFromTrigger(draft, workspace)) {
      return []
    }
    const signal = workspace.triggers.find((t) => t.event_type === draft.trigger)
    if (roots(draft.steps).length || (draft.trigger !== schedule && !signal?.scope)) {
      return ['agent']
    }
    const direct: StepKind[] = ['output']
    if (workspace.workflow_code && workspace.runners.length && signal?.external_delivery) {
      direct.push('code')
    }
    if (!draft.steps.some((step) => step.kind !== 'trigger' && step.inputs.includes(parent.id))) {
      direct.unshift('agent')
    }
    return direct
  }
  if (parent && !hasResult(parent, draft, workspace)) {
    return []
  }
  if (
    child &&
    (child.kind === 'trigger' ||
      hasTriggerInput(draft, child.inputs) ||
      (child.kind === 'output' && child.delivery === 'origin'))
  ) {
    return []
  }
  const trigger = workspace.triggers.find((t) => t.event_type === draft.trigger)
  const kinds: StepKind[] = ['agent', 'output']
  if (workspace.workflow_code && workspace.runners.length && trigger?.external_delivery) {
    kinds.push('code')
  }
  return kinds
}

export const canConnect = (draft: Draft, workspace: Workspace, source: string, target: string) => {
  const parent = draft.steps.find((s) => s.id === source)
  const child = draft.steps.find((s) => s.id === target)
  if (
    !parent ||
    !child ||
    !hasResult(parent, draft, workspace) ||
    child.kind === 'trigger' ||
    child.inputs.includes(source)
  ) {
    return false
  }
  if (parent.kind === 'trigger') {
    return !child.inputs.length && stepKinds(draft, workspace, { parent }).includes(child.kind)
  }
  if (hasTriggerInput(draft, child.inputs)) {
    return false
  }
  const seen = new Set<string>()
  const reachesTarget = (step: WorkflowStep): boolean => {
    if (step.id === target) {
      return true
    }
    if (seen.has(step.id) || step.kind === 'trigger') {
      return false
    }
    seen.add(step.id)
    return draft.steps.some((input) => step.inputs.includes(input.id) && reachesTarget(input))
  }
  return !reachesTarget(parent)
}
export type Connection = { source: string; target: string }
type ConnectedStep = Exclude<WorkflowStep, { kind: 'trigger' }>
const withCondition = (step: ConnectedStep, source: string, condition?: ConnectionCondition) => {
  const rules = { ...step.input_conditions }
  if (condition) {
    return { ...step, input_conditions: { ...rules, [source]: condition } }
  }
  delete rules[source]
  return { ...step, input_conditions: Object.keys(rules).length ? rules : undefined }
}

const removeInput = (step: WorkflowStep, source: string) =>
  step.kind === 'trigger' || !step.inputs.includes(source)
    ? step
    : { ...withCondition(step, source), inputs: step.inputs.filter((id) => id !== source) }

export const setCondition = (
  steps: WorkflowStep[],
  { source, target }: Connection,
  condition?: ConnectionCondition,
) =>
  steps.map((step) =>
    step.id === target && step.kind !== 'trigger' && step.inputs.includes(source)
      ? withCondition(step, source, condition)
      : step,
  )

export const disconnect = (steps: WorkflowStep[], { source, target }: Connection) =>
  steps.map((step) => (step.id === target ? removeInput(step, source) : step))

export const toggleInput = (steps: WorkflowStep[], source: string, target: string) =>
  steps.map((step) => {
    if (step.id !== target || step.kind === 'trigger') {
      return step
    }
    return step.inputs.includes(source)
      ? removeInput(step, source)
      : { ...step, inputs: [...step.inputs, source] }
  })

export const withoutStep = (steps: WorkflowStep[], id: string) =>
  steps.filter((step) => step.id !== id).map((step) => removeInput(step, id))

const rowHeight = 600
const columnWidth = 420

export const arrange = (steps: WorkflowStep[]) => {
  const depths = new Map<string, number>()
  const depth = (step: WorkflowStep): number => {
    const known = depths.get(step.id)
    if (known !== undefined) {
      return known
    }
    const level =
      step.kind === 'trigger'
        ? 0
        : 1 + Math.max(0, ...steps.filter((s) => step.inputs.includes(s.id)).map(depth))
    depths.set(step.id, level)
    return level
  }
  const columns = new Map<number, WorkflowStep[]>()
  for (const step of steps) {
    const level = depth(step)
    columns.set(level, [...(columns.get(level) ?? []), step])
  }
  return steps.map((step) => {
    const level = depth(step)
    const column = columns.get(level) ?? []
    const row = column.indexOf(step)
    return { ...step, x: level * columnWidth, y: (row - (column.length - 1) / 2) * rowHeight }
  })
}
export const place = (steps: WorkflowStep[], parent?: WorkflowStep) => {
  const x = parent ? parent.x + columnWidth : Math.max(...steps.map((s) => s.x))
  let y = parent?.y ?? Math.min(...steps.map((s) => s.y))
  const column = steps.filter((s) => Math.abs(s.x - x) < 380).sort((a, b) => a.y - b.y)
  for (const other of column) {
    if (Math.abs(other.y - y) < rowHeight) {
      y = other.y + rowHeight
    }
  }
  return { x, y }
}
