import { CanvasSkeleton } from './WorkflowSkeleton'
import { useWideLayout } from '@/hooks/useWideLayout'
import { Input } from '@/components/ui/input'
import { Textarea } from '@/components/ui/textarea'
import { SelectField } from '@/ui/SelectField'
import { SelectItem } from '@/components/ui/select'
import { lazy, Suspense, useEffect, useState } from 'react'
import { useMutation } from '@tanstack/react-query'
import {
  ArrowLeft,
  Check,
  Play,
  Bot,
  CodeXml,
  Send,
  LayoutGrid,
  Workflow as Flow,
  List,
} from 'lucide-react'
import {
  base,
  botPath,
  client,
  request,
  keys,
  type WorkflowStep,
  type Workspace,
  type Workflow,
  dateTime,
  WorkflowOrigin,
} from './api'
import { go, href } from '@/navigation'
import { Button } from '@/components/ui/button'
import { Notice } from '@/ui/Notice'
import { Step, type StepProps } from './Step'
import {
  draftFor,
  roots,
  available,
  serialize,
  schedule,
  run,
  matchesPolicy,
  type Draft,
} from './workflow'
import { ConnectionEditor } from './ConnectionEditor'
import { arrange, hasResult, place, stepKinds, toggleInput, type Connection } from './graph'
import { Simulator } from './Simulator'
import { Recovery, useRecovery } from './Recovery'
const Canvas = lazy(() => import('./Canvas').then((m) => ({ default: m.Canvas })))
type Props = { workspace: Workspace; workflow?: Workflow }
export const Editor = ({ workspace, workflow }: Props) => {
  const { data: review } = useRecovery(workspace.maintenance, workflow?.subscription.id)
  const [original] = useState(workflow)
  const [automatic, setAutomatic] = useState(original?.maintenance === 'automatic')
  const [goals, setGoals] = useState<Record<string, string>>({})
  const verifying = Boolean(
    automatic &&
    workflow?.draft &&
    review &&
    ![
      'workflows.repair.exhausted',
      'workflows.verification.inconclusive',
      'workflows.approval.requested',
    ].includes(review.status),
  )
  const back = () =>
    workflow?.subscription.origin === WorkflowOrigin.Bot ? go('workflows', 'bot') : go('workflows')
  const [baseline] = useState(() => {
    const initial = draftFor(workspace, workflow)
    return initial.steps.every((step) => step.x === 0 && step.y === 0)
      ? { ...initial, steps: arrange(initial.steps) }
      : initial
  })
  const [draft, setDraft] = useState(baseline)
  const [connection, editConnection] = useState<Connection>()
  const [revision, refit] = useState(0)
  const wide = useWideLayout()
  const [preview, setPreview] = useState(false)
  const [view, setView] = useState<boolean>()
  const list = view ?? !wide
  const update = (changes: Partial<Draft>) => setDraft((previous) => ({ ...previous, ...changes }))
  const primary = roots(draft.steps)[0]
  const bot = workspace.bots.find((b) => b.id === (primary?.bot_id ?? draft.owner))
  const maintainer = bot?.id ?? ''
  const goal =
    goals[maintainer] ?? (maintainer === original?.bot_id ? (original.maintenance_goal ?? '') : '')
  const full = draft.steps.length >= 128
  const kinds = stepKinds(draft, workspace)
  const add: StepProps['add'] = (kind, { parent, child, position: drop } = {}) => {
    const position = {
      id: 'step_' + crypto.getRandomValues(new Uint32Array(2)).join('_'),
      ...(drop ?? place(draft.steps, parent)),
      inputs: parent ? [parent.id] : [],
    }
    let step: WorkflowStep
    if (kind === 'agent') {
      step = {
        ...position,
        kind,
        instruction: '',
        bot_id:
          (parent?.kind === 'agent' ? parent.bot_id : bot?.id) ?? available(workspace)[0]?.id ?? '',
      }
    } else if (kind === 'code') {
      const runner = workspace.runners[0]
      if (!workspace.workflow_code || !runner) {
        return
      }
      step = {
        ...position,
        kind,
        policy: workspace.workflow_code,
        language: runner.language,
        source: runner.template,
      }
    } else {
      step = {
        ...position,
        kind,
        title: '',
        delivery: draft.trigger === schedule || trigger?.scope ? 'notification' : 'activity',
      }
    }
    const steps = [...draft.steps, step]
    update({ steps: child ? toggleInput(steps, step.id, child.id) : steps })
    if (!drop) {
      refit((previous) => previous + 1)
    }
    if (list) {
      requestAnimationFrame(() =>
        document.getElementById('step-' + step.id)?.scrollIntoView({ block: 'center' }),
      )
    }
    return step.id
  }
  const trigger = workspace.triggers.find((t) => t.event_type === draft.trigger)
  const save = useMutation({
    mutationFn: async (saveDraft: boolean) => {
      if (!bot || !trigger || (!primary && draft.trigger !== schedule && !trigger.scope)) {
        throw new Error('Connect the trigger to an agent.')
      }
      if (
        !saveDraft &&
        trigger.scope &&
        draft.conditions.some((c) => typeof c.value === 'string' && !c.value.trim())
      ) {
        throw new Error('Choose a value for each filter or remove the empty filter.')
      }
      const start = draft.steps.find((step) => step.kind === 'trigger')
      if (
        !primary &&
        start &&
        !start.text?.trim() &&
        draft.steps.some((step) => step.kind === 'output' && step.inputs.includes(start.id))
      ) {
        throw new Error('Enter the fixed message on the trigger.')
      }
      if (
        draft.trigger === schedule &&
        draft.runAt !== undefined &&
        !(Date.parse(draft.runAt) > Date.now())
      ) {
        throw new Error('Choose a future time.')
      }
      if (automatic && !goal.trim()) {
        throw new Error('Enter a goal under Automatic maintenance before saving.')
      }
      if (!draft.title.trim()) {
        throw new Error('Give your workflow a name.')
      }
      const usesCode = draft.steps.some((step) => step.kind === 'code')
      if (usesCode && (!workspace.workflow_code || !trigger.external_delivery)) {
        throw new Error(
          'Code requires an enabled sandbox, admin access and a trigger that allows external delivery.',
        )
      }
      for (const [index, step] of draft.steps.entries()) {
        if (step.kind === 'code' && !matchesPolicy(step, workspace.workflow_code)) {
          throw new Error('Review the new sandbox settings for step ' + (index + 1) + '.')
        }
        if (
          step.kind === 'code' &&
          !workspace.runners.some((runner) => runner.language === step.language)
        ) {
          throw new Error('Choose an available language for step ' + (index + 1) + '.')
        }
        if (step.kind === 'code' && !step.source.trim()) {
          throw new Error('Add code to step ' + (index + 1) + '.')
        }
        if (
          !hasResult(step, draft, workspace) &&
          draft.steps.some((next) => next.kind !== 'trigger' && next.inputs.includes(step.id))
        ) {
          throw new Error(
            'Step ' +
              (index + 1) +
              ' cannot confirm delivery. Choose a different output or disconnect its next steps.',
          )
        }
        if (step.kind !== 'trigger' && !step.inputs.length) {
          throw new Error('Connect step ' + (index + 1) + ' to an earlier step or remove it.')
        }
        if (!saveDraft && step.kind === 'output' && step.delivery === 'plugin' && !step.target?.trim()) {
          throw new Error('Add a destination to step ' + (index + 1) + ' or save a draft.')
        }
        if (step.kind === 'agent' && !step.instruction.trim()) {
          throw new Error('Describe the task in step ' + (index + 1) + '.')
        }
        if (
          step.kind === 'output' &&
          step.delivery === 'origin' &&
          (step.inputs.length !== 1 || step.inputs[0] !== primary?.id)
        ) {
          throw new Error(
            'Only the first agent can reply where the workflow started. Choose another delivery or reconnect the output.',
          )
        }
      }
      if (!trigger.scope && draft.trigger !== schedule && roots(draft.steps).length > 1) {
        throw new Error('For this trigger, connect one agent first, then branch from that agent.')
      }
      if (
        draft.steps.filter((step) => step.kind === 'output' && step.delivery === 'origin').length > 1
      ) {
        throw new Error('Keep just one reply to the original conversation.')
      }
      if (!saveDraft && trigger.requires_connection && !bot.connections.includes(trigger.plugin)) {
        throw new Error('The bot needs a connection to this plugin.')
      }
      return request<Workflow>(base + botPath(bot) + '/workflows', 'POST', {
        ...serialize(draft, primary, original, !planChanged),
        maintenance: automatic ? 'automatic' : 'manual',
        maintenance_goal: automatic ? goal.trim() : null,
        revision_id: original?.revision_id,
        draft: saveDraft,
      })
    },
    onSuccess: async () => {
      await client.invalidateQueries({ queryKey: keys.workflows })
      await client.invalidateQueries({ queryKey: ['workflow-recovery', original?.subscription.id] })
      back()
    },
  })
  const execute = useMutation({
    mutationFn: async () => {
      if (!bot || !workflow) {
        throw new Error('Save the workflow before running it.')
      }
      return run(bot, workflow.subscription.id)
    },
  })
  const planChanged = JSON.stringify(draft) !== JSON.stringify(baseline)
  const dirty =
    planChanged ||
    automatic !== (original?.maintenance === 'automatic') ||
    (automatic && goal !== (original?.maintenance_goal ?? ''))
  useEffect(() => {
    if (!dirty || save.isSuccess) {
      return
    }
    const warn = (event: BeforeUnloadEvent) => event.preventDefault()
    const guard = (event: MouseEvent) => {
      if (
        event.target instanceof Element &&
        event.target.closest('a[href^="#/"]') &&
        !event.metaKey &&
        !event.ctrlKey &&
        !confirm('Discard unsaved changes?')
      ) {
        event.preventDefault()
      }
    }
    const guardJump = (event: Event) => {
      if (!confirm('Discard unsaved changes?')) {
        event.preventDefault()
      }
    }
    window.addEventListener('tanuki:jump', guardJump)
    document.addEventListener('click', guard, true)
    window.addEventListener('beforeunload', warn)
    return () => {
      window.removeEventListener('tanuki:jump', guardJump)
      document.removeEventListener('click', guard, true)
      window.removeEventListener('beforeunload', warn)
    }
  }, [dirty, save.isSuccess])
  const props = { workspace, draft, update, add, full, editConnection }
  return (
    <>
      <div className="flex flex-wrap items-center gap-1 border-b bg-card p-2 sm:gap-2 sm:p-3 md:px-6">
        <Button
          size="icon-sm"
          variant="ghost"
          aria-label="Back to workflows"
          onClick={() => {
            if (!dirty || confirm('Discard unsaved changes?')) {
              back()
            }
          }}
        >
          <ArrowLeft />
        </Button>
        <h1 className="sr-only">Workflow editor</h1>
        <Input
          className="min-w-0 flex-1 max-sm:px-1 border-transparent font-semibold shadow-none hover:border-input md:text-base dark:bg-transparent"
          maxLength={90}
          aria-label="Workflow name"
          value={draft.title}
          onFocus={(e) => e.target.select()}
          onChange={(e) => update({ title: e.target.value })}
        />
        <div className="order-last flex w-full flex-wrap items-center gap-1 max-sm:[&_button]:px-1.5 rounded-lg border bg-sidebar p-0.5 lg:order-none lg:w-auto">
          <Button size="sm" variant="ghost" disabled={full} onClick={() => add('agent')}>
            <Bot className="text-chart-2" />
            Add agent
          </Button>
          <Button size="sm" variant="ghost" disabled={full} onClick={() => add('output')}>
            <Send className="text-chart-3" />
            Add output
          </Button>
          {kinds.includes('code') && (
            <Button size="sm" variant="ghost" disabled={full} onClick={() => add('code')}>
              <CodeXml className="text-chart-4" />
              Add code
            </Button>
          )}
          {!list && (
            <Button
              size="sm"
              variant="ghost"
              className="ml-auto"
              onClick={() => {
                update({ steps: arrange(draft.steps) })
                refit((previous) => previous + 1)
              }}
            >
              <LayoutGrid />
              <span className="max-[360px]:sr-only">Arrange</span>
            </Button>
          )}
        </div>
        <div className="ml-auto flex items-center gap-1 sm:gap-2 max-sm:[&_button]:px-2">
          <small className="mr-2 hidden xl:inline">
            {full ? 'Step limit reached' : draft.steps.length + ' steps'}
            {dirty ? ' · Unsaved' : ''}
          </small>
          <Button
            size="sm"
            variant="outline"
            title={list ? 'Switch to canvas' : 'Switch to list'}
            onClick={() => setView(!list)}
          >
            {list ? <Flow /> : <List />}
            <span className="max-sm:sr-only">{list ? 'Canvas' : 'List'}</span>
          </Button>
          <Button
            variant="outline"
            size="sm"
            aria-expanded={preview}
            onClick={() => setPreview(!preview)}
          >
            Simulate
          </Button>
          {workflow && !workflow.draft && draft.trigger === schedule && (
            <Button
              variant="outline"
              size="sm"
              title={dirty ? 'Save changes before running' : 'Run this schedule now'}
              disabled={dirty || execute.isPending}
              onClick={() => execute.mutate()}
            >
              <Play />
              <span className="max-sm:sr-only">Run now</span>
            </Button>
          )}
          {(!workflow || workflow.draft) && (
            <Button
              size="sm"
              variant="outline"
              onClick={() => save.mutate(true)}
              disabled={save.isPending || verifying}
            >
              Save draft
            </Button>
          )}
          <Button size="sm" onClick={() => save.mutate(false)} disabled={save.isPending || verifying}>
            <Check className="max-sm:hidden" />
            {save.isPending ? (
              'Saving…'
            ) : (
              <span>
                {!workflow || workflow.draft ? 'Activate' : 'Save'}
                <span className="max-sm:sr-only"> workflow</span>
              </span>
            )}
          </Button>
        </div>
      </div>
      {workspace.maintenance && (
        <details
          className="max-h-64 shrink-0 overflow-auto border-b bg-card px-5 py-2 text-sm"
          open={automatic && (!original?.maintenance_goal || original.bot_id !== maintainer)}
        >
          <summary className="cursor-pointer font-medium">
            {automatic ? 'Automatic maintenance' : 'Manual maintenance'}
            <span className="ml-2 font-normal text-muted-foreground">
              {automatic ? bot?.display_name : 'Notify me of failures'}
            </span>
          </summary>
          <div className="mt-3 flex flex-col items-start gap-3 sm:flex-row">
            <SelectField
              aria-label="Maintenance mode"
              className="sm:w-40"
              value={automatic ? 'automatic' : 'manual'}
              onValueChange={(mode) => setAutomatic(mode === 'automatic')}
            >
              <SelectItem value="manual">Manual</SelectItem>
              <SelectItem value="automatic">Automatic</SelectItem>
            </SelectField>
            {automatic ? (
              <label className="w-full max-w-3xl space-y-1">
                <span>What should {bot?.display_name ?? 'the bot'} maintain?</span>
                <Textarea
                  rows={2}
                  value={goal}
                  required
                  placeholder="Describe when to act, what to do and when to stay quiet."
                  onChange={(event) => setGoals({ ...goals, [maintainer]: event.target.value })}
                />
                <span className="block text-xs text-muted-foreground">
                  Update the goal when you change the intended behaviour. The bot checks the saved
                  workflow and can repair future failures within its permissions. Checks use the bot’s
                  budget.
                </span>
              </label>
            ) : (
              <p className="py-2 text-muted-foreground">
                The watchdog reports failures privately. Only you and other editors can change the
                workflow.
              </p>
            )}
          </div>
        </details>
      )}
      {preview && <Simulator steps={draft.steps} />}
      {workflow && <Recovery review={review} workflow={workflow} />}
      {(save.error || execute.error) && <Notice error={save.error ?? execute.error} />}
      {execute.isSuccess && (
        <p role="status" className="px-5 py-2">
          Run queued.{' '}
          <a className="text-primary underline" href={href('activity', 'turns')}>
            Follow in Activity
          </a>
        </p>
      )}
      {workflow?.subscription.expires_at && (
        <p className="px-5 py-2">Expires {dateTime(workflow.subscription.expires_at)}</p>
      )}
      {connection && (
        <ConnectionEditor
          steps={draft.steps}
          connection={connection}
          close={() => editConnection(undefined)}
          update={(steps) => {
            update({ steps })
            editConnection(undefined)
          }}
        />
      )}
      {list ? (
        <div className="grid grid-cols-1 [&>[data-slot=card]]:w-full [&>[data-slot=card]]:max-w-xl [&_.grip]:cursor-default [&_.grip>svg]:hidden [&_.grip>button]:ml-auto content-start justify-items-center gap-5 overflow-auto bg-sidebar p-4">
          {draft.steps.map((step) => (
            <Step key={step.id} step={step} {...props} />
          ))}
        </div>
      ) : (
        <div className="canvas min-h-72 flex-1 bg-sidebar">
          <Suspense fallback={<CanvasSkeleton />}>
            <Canvas {...props} revision={revision} />
          </Suspense>
        </div>
      )}
    </>
  )
}
