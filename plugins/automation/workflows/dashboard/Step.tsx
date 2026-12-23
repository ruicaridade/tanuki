import { ExtensionSlot } from '@/extensions/ExtensionSlot'
import { Skeleton } from '@/components/ui/skeleton'
import { Card } from '@/components/ui/card'
import { Label } from '@/components/ui/label'
import { SelectItem } from '@/components/ui/select'
import { SelectField } from '@/ui/SelectField'
import { Textarea } from '@/components/ui/textarea'
import { Input } from '@/components/ui/input'
import { Badge } from '@/components/ui/badge'
import { cn } from '@/lib/utils'
import { Checkbox } from '@/components/ui/checkbox'
import { lazy, Suspense, useState } from 'react'
import {
  Bell,
  Bot as Agent,
  Clock,
  CodeXml,
  GripHorizontal,
  ChevronRight,
  Zap,
  Trash2,
  Plus,
  Cable,
  GitBranch,
} from 'lucide-react'
import { label, modelName, type WorkflowStep, type OutputStep, type Workspace } from './api'
import { Portrait } from '@/ui/Portrait'
import { available, roots, schedule, type Draft } from './workflow'
import { TriggerPicker } from './TriggerPicker'
import { CodeFields } from './CodeFields'
import { Conditions } from './Conditions'
import { extensionFor } from '@/extensions/registry'
import { Button } from '@/components/ui/button'
import { describeCondition } from './connectionLabels'
import {
  type Connection,
  type StepKind,
  type Placement,
  canConnect,
  hasResult,
  stepKinds,
  toggleInput,
  withoutStep,
} from './graph'
const WorkflowSetup = lazy(() =>
  import('./WorkflowSetup').then((module) => ({ default: module.WorkflowSetup })),
)
export type StepProps = {
  step: WorkflowStep
  workspace: Workspace
  draft: Draft
  update: (changes: Partial<Draft>) => void
  add: (kind: StepKind, placement?: Placement) => string | undefined
  editConnection: (connection: Connection) => void
  full: boolean
}
export const Step = ({ step, workspace, draft, update, add, full, editConnection }: StepProps) => {
  const [showInputs, setShowInputs] = useState(step.kind !== 'trigger' && !step.inputs.length)
  const trigger = workspace.triggers.find((t) => t.event_type === draft.trigger)
  const scheduled = draft.trigger === schedule
  const automated = scheduled || trigger?.scope
  const bots = available(workspace)
  const id = step.kind
  const primary = roots(draft.steps)[0]
  const bot = bots.find(
    (b) => b.id === (step.kind === 'agent' ? step.bot_id : (primary?.bot_id ?? draft.owner)),
  )
  const replace = (next: WorkflowStep) =>
    update({ steps: draft.steps.map((s) => (s.id === next.id ? next : s)) })
  const number = draft.steps.indexOf(step) + 1
  const reply =
    trigger?.reply &&
    step.kind === 'output' &&
    !Object.keys(step.input_conditions ?? {}).length &&
    step.inputs.length === 1 &&
    step.inputs[0] === primary?.id
  const action =
    step.kind === 'output' && step.delivery === 'plugin' && step.plugin
      ? workspace.actions[step.plugin]
      : undefined
  const chainable = hasResult(step, draft, workspace)
  const nextSteps = stepKinds(draft, workspace, { parent: step })
  const hasChildren = draft.steps.some(
    (next) => next.kind !== 'trigger' && next.inputs.includes(step.id),
  )
  const Icon =
    id === 'trigger'
      ? scheduled
        ? Clock
        : Zap
      : id === 'agent'
        ? Agent
        : id === 'code'
          ? CodeXml
          : Bell
  return (
    <Card
      id={'step-' + step.id}
      className={cn(
        'min-w-0 scroll-m-5 gap-0 rounded-2xl py-0 shadow-md shadow-foreground/5 ',
        id === 'agent' ? 'w-84' : 'w-80',
      )}
    >
      <header className="grip flex cursor-grab items-center gap-2.5 rounded-t-2xl border-b bg-muted/40 px-4 py-3 active:cursor-grabbing">
        <span
          className={cn(
            'grid size-8 place-items-center rounded-lg bg-current/10',
            id === 'trigger'
              ? 'text-chart-1'
              : id === 'agent'
                ? 'text-chart-2'
                : id === 'code'
                  ? 'text-chart-4'
                  : 'text-chart-3',
          )}
        >
          <Icon size={18} />
        </span>
        <h2 className="text-sm">{label(id)}</h2>
        <span className="text-xs tabular-nums text-muted-foreground">#{number}</span>
        <GripHorizontal className="ml-auto text-muted-foreground" size={20} />
        {id !== 'trigger' && (
          <Button
            className="nodrag hover:text-destructive"
            size="icon-sm"
            variant="ghost"
            aria-label={'Remove step ' + number}
            onClick={() => {
              if (
                ((step.kind === 'agent' && step.instruction.trim()) ||
                  (step.kind === 'code' && step.source.trim())) &&
                !confirm('Remove this task and its connections?')
              ) {
                return
              }
              update({ steps: withoutStep(draft.steps, step.id) })
            }}
          >
            <Trash2 />
          </Button>
        )}
      </header>
      <div className="nodrag nopan nowheel grid min-w-0 grid-cols-1 gap-3 p-4 [&_textarea]:font-normal [&_input]:font-normal [&_p]:text-xs [&_p]:leading-relaxed [&_p:not(.text-destructive)]:text-muted-foreground">
        {id === 'trigger' && (
          <>
            <TriggerPicker
              value={trigger}
              options={workspace.triggers}
              choose={(nextTrigger) => {
                const next = nextTrigger.event_type
                const automatic = next === schedule || nextTrigger.scope
                const connected =
                  nextTrigger.requires_connection && !bot?.connections.includes(nextTrigger.plugin)
                    ? bots.find((b) => b.connections.includes(nextTrigger.plugin))
                    : undefined
                update({
                  steps: draft.steps.map((s) => {
                    if (s.kind === 'output') {
                      if (
                        s.delivery === 'activity' ||
                        (automatic && s.delivery === 'notification') ||
                        (s.delivery === 'plugin' && nextTrigger.external_delivery)
                      ) {
                        return s
                      }
                      return {
                        ...s,
                        delivery: automatic ? 'notification' : 'activity',
                        plugin: '',
                        target: '',
                      }
                    }
                    if (s === primary && connected) {
                      return { ...s, bot_id: connected.id }
                    }
                    return s
                  }),
                  trigger: next,
                  conditions: [],
                  inConversation: false,
                })
              }}
            />
            {trigger?.scope && (
              <p>
                {trigger.scope === 'personal'
                  ? 'Only your own activity can start this workflow.'
                  : trigger.scope === 'bot'
                    ? 'Watches bots you can edit.'
                    : 'Watches workspace activity.'}{' '}
                {draft.trigger.startsWith('bot.turn.') || trigger.scope === 'personal'
                  ? 'Message text stays private.'
                  : ''}
              </p>
            )}
            {trigger?.scope && trigger.fields.length > 0 && (
              <details className="group/fields text-xs text-muted-foreground">
                <summary className="flex items-center gap-1">
                  <ChevronRight className="group-open/fields:rotate-90" size={14} />
                  Details sent to the agent
                </summary>
                <div className="mt-2 flex flex-wrap gap-1">
                  {[
                    'Event type',
                    'Time',
                    ...trigger.fields.map((f) => (f === 'bot_id' ? 'Bot ID' : label(f))),
                  ].map((f) => (
                    <Badge key={f} variant="secondary">
                      {f}
                    </Badge>
                  ))}
                </div>
              </details>
            )}
            {automated && !primary && step.kind === 'trigger' && (
              <>
                <Label>
                  Run as
                  <SelectField value={draft.owner} onValueChange={(owner) => update({ owner })}>
                    {bots.map((b) => (
                      <SelectItem key={b.id} value={b.id}>
                        {b.display_name}
                      </SelectItem>
                    ))}
                  </SelectField>
                </Label>
                <Label>
                  {trigger?.scope && trigger.external_delivery
                    ? 'Message · use {event} for event details'
                    : 'Fixed message'}
                  <Textarea
                    value={step.text ?? ''}
                    maxLength={4000}
                    rows={3}
                    onChange={(event) => replace({ ...step, text: event.target.value || null })}
                  />
                </Label>
              </>
            )}
            <ExtensionSlot
              key={draft.trigger}
              name="workflows.trigger.editor"
              context={{ trigger, draft, update, bot: workspace.user.admin ? bot : undefined }}
              loading={<Skeleton className="h-20 w-full" />}
            >
              <Conditions
                trigger={trigger}
                bots={bots}
                workspace={workspace}
                conditions={draft.conditions}
                set={(conditions) => update({ conditions })}
              />
              {!trigger?.scope && (
                <Label className="flex cursor-pointer items-center gap-2 rounded-md p-1.5 text-xs hover:bg-muted">
                  <Checkbox
                    checked={draft.inConversation}
                    onCheckedChange={(checked) => update({ inConversation: checked === true })}
                  />
                  Only in an active conversation
                </Label>
              )}
            </ExtensionSlot>
          </>
        )}
        {step.kind !== 'trigger' && (
          <details
            className="group/sources min-w-0 rounded-lg bg-muted/70 p-2.5 text-xs text-muted-foreground"
            open={showInputs}
            onToggle={(event) => setShowInputs(event.currentTarget.open)}
          >
            <summary
              className={cn(
                'flex min-w-0 items-center gap-1.5 list-none hover:text-foreground group-open/sources:mb-2 [&::-webkit-details-marker]:hidden',
                !step.inputs.length && 'text-primary',
              )}
            >
              <Cable size={15} className="shrink-0" />
              <span className="truncate">
                {step.inputs.length
                  ? 'From ' +
                    step.inputs
                      .map((input) => '#' + (draft.steps.findIndex((s) => s.id === input) + 1))
                      .join(', ')
                  : 'Choose inputs'}
              </span>
              {Object.keys(step.input_conditions ?? {}).length > 0 && (
                <GitBranch size={14} className="shrink-0 text-primary" aria-label="Conditional inputs" />
              )}
              <ChevronRight size={14} className="ml-auto shrink-0 group-open/sources:rotate-90" />
            </summary>
            {showInputs &&
              draft.steps.map((source, index) => {
                const selected = step.inputs.includes(source.id)
                if (!selected && !canConnect(draft, workspace, source.id, step.id)) {
                  return null
                }
                const condition = step.input_conditions?.[source.id]
                const name =
                  source.kind === 'agent'
                    ? bots.find((b) => b.id === source.bot_id)?.display_name
                    : source.kind === 'output'
                      ? label(source.delivery === 'plugin' ? source.plugin || 'output' : source.delivery)
                      : label(source.kind)
                return (
                  <div key={source.id} className="flex min-w-0 items-center gap-1">
                    <Label
                      className="flex flex-1 cursor-pointer items-center gap-2 rounded-md p-1.5 text-xs hover:bg-muted"
                      title={source.kind === 'agent' ? source.instruction : undefined}
                    >
                      <Checkbox
                        checked={selected}
                        onCheckedChange={() =>
                          update({ steps: toggleInput(draft.steps, source.id, step.id) })
                        }
                      />
                      <span className="truncate min-w-0">
                        {index + 1} · {name}
                        {source.kind === 'agent' && source.instruction.trim()
                          ? ' · ' + source.instruction
                          : ''}
                      </span>
                    </Label>
                    {selected &&
                      source.kind !== 'trigger' &&
                      !(step.kind === 'output' && step.delivery === 'origin') && (
                        <Button
                          type="button"
                          variant="ghost"
                          size="sm"
                          className="h-8 min-w-0 max-w-1/2 gap-1 px-2 text-xs text-primary"
                          aria-label={'Edit connection from step ' + (index + 1) + ' to step ' + number}
                          title={condition ? describeCondition(condition) : 'Add a condition'}
                          onClick={() => editConnection({ source: source.id, target: step.id })}
                        >
                          <GitBranch />
                          <span className="truncate">
                            {condition ? describeCondition(condition) : 'Add condition'}
                          </span>
                        </Button>
                      )}
                  </div>
                )
              })}
            <p>
              {step.inputs.length > 1
                ? 'Waits for all paths to finish. Runs once with matching inputs, or skips if none match.'
                : 'Select the steps that supply this input.'}
            </p>
          </details>
        )}
        {step.kind === 'agent' && (
          <>
            <Label>
              Task
              <Textarea
                placeholder={
                  trigger?.scope
                    ? 'What should this bot do when the event happens?'
                    : 'Find the top five stories from the past day. Include a link to each one.'
                }
                required
                value={step.instruction}
                rows={5}
                maxLength={4000}
                onChange={(e) => replace({ ...step, instruction: e.target.value })}
              />
            </Label>
            <div className="flex items-center gap-2">
              {bot && <Portrait bot={bot} size={38} />}
              <SelectField
                aria-label="Choose bot"
                value={step.bot_id}
                onValueChange={(value) => replace({ ...step, bot_id: value })}
              >
                {bots.map((b) => (
                  <SelectItem key={b.id} value={b.id}>
                    {b.display_name}
                  </SelectItem>
                ))}
              </SelectField>
            </div>
            {bot && (
              <p className="text-xs text-muted-foreground break-words">
                {[modelName(workspace, bot), ...bot.connections.map(label)].join(' · ')}
              </p>
            )}
            {!automated && primary && step.bot_id !== primary.bot_id && (
              <p>
                Private triggers can only pass results to the first bot. This step will run on public
                triggers.
              </p>
            )}
            {primary === step && trigger?.requires_connection && (
              <>
                {!bot?.connections.includes(trigger.plugin) && (
                  <p className="text-destructive">
                    Connect this bot to {label(trigger.plugin)} before activation. You can save a draft
                    now.
                  </p>
                )}
                {workspace.user.admin && bot && (
                  <Suspense fallback={<Skeleton className="h-8 w-full" />}>
                    <WorkflowSetup bot={bot} workspace={workspace} plugin={trigger.plugin} />
                  </Suspense>
                )}
              </>
            )}
          </>
        )}
        {step.kind === 'code' && (
          <CodeFields
            step={step}
            number={number}
            runners={workspace.runners}
            policy={trigger?.external_delivery ? workspace.workflow_code : null}
            replace={replace}
          />
        )}
        {step.kind === 'output' && (
          <>
            <Label>
              Delivery
              <SelectField
                value={step.delivery === 'plugin' ? 'plugin:' + step.plugin : step.delivery}
                onValueChange={(value) =>
                  replace(
                    value.startsWith('plugin:')
                      ? { ...step, delivery: 'plugin', plugin: value.slice(7), target: '', title: '' }
                      : { ...step, delivery: value as OutputStep['delivery'], plugin: '', target: '' },
                  )
                }
              >
                {trigger?.external_delivery &&
                  Object.keys(workspace.destinations).map((name) => (
                    <SelectItem
                      key={name}
                      value={'plugin:' + name}
                      disabled={hasChildren && !workspace.actions[name]?.returns_result}
                    >
                      {workspace.actions[name]?.label ?? label(name)}
                    </SelectItem>
                  ))}
                {automated && <SelectItem value="notification">Dashboard notification</SelectItem>}
                {(reply || step.delivery === 'origin') && (
                  <SelectItem
                    disabled={!reply || (hasChildren && !trigger?.reply_result)}
                    value="origin"
                  >
                    Reply where it started
                  </SelectItem>
                )}
                <SelectItem value="activity">
                  {automated ? 'Activity only' : 'No automatic reply'}
                </SelectItem>
              </SelectField>
            </Label>
            {step.delivery === 'plugin' && step.plugin ? (
              <>
                <ExtensionSlot
                  key={step.plugin}
                  name="workflows.output.editor"
                  context={{
                    step,
                    bot: workspace.user.admin ? bot : undefined,
                    update: (changes) => replace({ ...step, ...changes }),
                  }}
                >
                  <Label>
                    {label(step.plugin)} destination
                    <Input
                      value={step.target ?? ''}
                      maxLength={500}
                      onChange={(event) => replace({ ...step, target: event.target.value })}
                    />
                  </Label>
                  <p>{workspace.destinations[step.plugin]}</p>
                  {action?.title_label && (
                    <Label>
                      {action.title_label}
                      <Input
                        placeholder={draft.title}
                        value={step.title}
                        maxLength={200}
                        onChange={(event) => replace({ ...step, title: event.target.value })}
                      />
                    </Label>
                  )}
                </ExtensionSlot>
                {action?.requires_connection && bot && !bot.connections.includes(step.plugin) && (
                  <p className="text-destructive">
                    Connect {bot.display_name} to {label(step.plugin)} with write access before
                    activating.
                  </p>
                )}
                {workspace.user.admin &&
                  bot &&
                  step.plugin &&
                  extensionFor(workspace, step.plugin)?.connection && (
                    <Suspense fallback={<Skeleton className="h-8 w-full" />}>
                      <WorkflowSetup bot={bot} workspace={workspace} plugin={step.plugin} />
                    </Suspense>
                  )}
                <p>
                  Only bot owners can activate this output. Everyone at the destination will see the full
                  result.
                </p>
              </>
            ) : step.delivery === 'notification' ? (
              <>
                <Label>
                  Notification title
                  <Input
                    placeholder={draft.title || 'Morning brief'}
                    value={step.title}
                    maxLength={300}
                    onChange={(e) => replace({ ...step, title: e.target.value })}
                  />
                </Label>
                <p>The workflow creator gets the result in their Tanuki inbox.</p>
              </>
            ) : (
              <p>
                {step.delivery === 'origin'
                  ? 'Send the bot’s response back to the conversation.'
                  : automated
                    ? 'Track the run in Activity. No notification will be sent.'
                    : 'To send the result elsewhere, describe where to send it in the task and connect the right tools.'}
              </p>
            )}
            <p className="border-t pt-2">
              {!chainable
                ? 'This destination does not confirm delivery. The branch ends here.'
                : step.delivery === 'plugin' || step.delivery === 'origin'
                  ? 'Next steps receive a receipt once delivery is confirmed.'
                  : 'Next steps receive the original result.'}
            </p>
          </>
        )}
      </div>
      {nextSteps.length > 0 && (
        <footer className="flex flex-wrap gap-1 border-t p-2 nodrag nopan">
          {nextSteps.map((kind) => (
            <Button
              key={kind}
              disabled={full}
              variant="ghost"
              size="sm"
              onClick={() => add(kind, { parent: step })}
              aria-label={'Add ' + kind + ' after step ' + number}
            >
              <Plus />
              {label(kind)}
            </Button>
          ))}
        </footer>
      )}
    </Card>
  )
}
