import type { WorkflowStep, Workspace } from '../api'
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
    return (
      child.kind === 'agent' &&
      !child.inputs.length &&
      (draft.trigger === schedule ||
        workspace.triggers.some((t) => t.event_type === draft.trigger && t.scope) ||
        !roots(draft.steps).length)
    )
  }
  if (draft.steps.some((s) => s.kind === 'trigger' && child.inputs.includes(s.id))) {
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
export const toggleInput = (steps: WorkflowStep[], source: string, target: string) =>
  steps.map((s) => {
    if (s.id !== target || s.kind === 'trigger') {
      return s
    }
    return {
      ...s,
      inputs: s.inputs.includes(source) ? s.inputs.filter((id) => id !== source) : [...s.inputs, source],
    }
  })
export const withoutStep = (steps: WorkflowStep[], id: string) =>
  steps
    .filter((s) => s.id !== id)
    .map((s) => (s.kind === 'trigger' ? s : { ...s, inputs: s.inputs.filter((input) => input !== id) }))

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
