import { useState } from 'react'
import { Bell, Bot as Agent, Clock, GripHorizontal, Zap, Trash2, Plus, Cable } from 'lucide-react'
import { label, modelName, type WorkflowStep, type OutputStep, type Workspace } from '../api'
import { Portrait } from '../ui/Portrait'
import { available, roots, schedule, type Draft } from './workflow'
import { Conditions } from './Conditions'
import { triggerEditor } from '../extensions/registry'
import { Button } from '../ui/Button'
import { canConnect, toggleInput, withoutStep } from './graph'
export type StepProps = {
  step: WorkflowStep
  workspace: Workspace
  draft: Draft
  update: (changes: Partial<Draft>) => void
  add: (kind: 'agent' | 'output', parent?: WorkflowStep) => void
  full: boolean
}
export const Step = ({ step, workspace, draft, update, add, full }: StepProps) => {
  const [showInputs, setShowInputs] = useState(step.kind !== 'trigger' && !step.inputs.length)
  const trigger = workspace.triggers.find((t) => t.event_type === draft.trigger)
  const TriggerEditor = trigger && triggerEditor(trigger.plugin)
  const scheduled = draft.trigger === schedule
  const bots = available(workspace)
  const id = step.kind
  const primary = roots(draft.steps)[0]
  const bot = bots.find((b) => b.id === (step.kind === 'agent' ? step.bot_id : primary?.bot_id))
  const replace = (next: WorkflowStep) =>
    update({ steps: draft.steps.map((s) => (s.id === next.id ? next : s)) })
  const number = draft.steps.indexOf(step) + 1
  const reply =
    trigger?.reply &&
    step.kind === 'output' &&
    step.inputs.length === 1 &&
    step.inputs[0] === primary?.id
  const Icon = id === 'trigger' ? (scheduled ? Clock : Zap) : id === 'agent' ? Agent : Bell
  return (
    <section id={'step-' + step.id} className={'step ' + id}>
      <header className="grip">
        <span>
          <Icon size={18} />
        </span>
        <h2>
          {number} · {label(id)}
        </h2>
        <GripHorizontal className="ml-auto text-muted-foreground" size={20} />
        {id !== 'trigger' && (
          <Button
            className="nodrag hover:text-danger"
            size="smallIcon"
            variant="ghost"
            aria-label={'Remove step ' + number}
            onClick={() => {
              if (
                step.kind === 'agent' &&
                step.instruction.trim() &&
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
      <div className="step-content nodrag nopan nowheel">
        {id === 'trigger' && (
          <>
            <label>
              <span className="sr-only">Trigger type</span>
              <select
                value={draft.trigger}
                onChange={(e) => {
                  const next = e.target.value
                  const nextTrigger = workspace.triggers.find((t) => t.event_type === next)
                  const connected =
                    nextTrigger?.requires_connection && !bot?.connections.includes(nextTrigger.plugin)
                      ? bots.find((b) => b.connections.includes(nextTrigger.plugin))
                      : undefined
                  update({
                    steps: draft.steps.map((s) => {
                      if (s.kind === 'output') {
                        return { ...s, delivery: next === schedule ? 'notification' : 'activity' }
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
              >
                {workspace.triggers.map((t) => (
                  <option key={t.event_type} value={t.event_type}>
                    {t.event_type === schedule ? 'Schedule' : label(t.event_type)}
                  </option>
                ))}
              </select>
            </label>
            {TriggerEditor ? (
              <TriggerEditor draft={draft} update={update} />
            ) : (
              <>
                <Conditions
                  fields={trigger?.fields ?? []}
                  conditions={draft.conditions}
                  set={(conditions) => update({ conditions })}
                />
                <label className="check">
                  <input
                    type="checkbox"
                    checked={draft.inConversation}
                    onChange={(e) => update({ inConversation: e.target.checked })}
                  />
                  Only in an active conversation
                </label>
              </>
            )}
          </>
        )}
        {step.kind !== 'trigger' && (
          <details
            className="inputs"
            open={showInputs}
            onToggle={(event) => setShowInputs(event.currentTarget.open)}
          >
            <summary className={step.inputs.length ? '' : 'text-primary'}>
              <Cable size={15} className="inline mx-1" />
              {step.inputs.length
                ? 'From ' +
                  step.inputs
                    .map((input) => '#' + (draft.steps.findIndex((s) => s.id === input) + 1))
                    .join(', ')
                : 'Choose inputs'}
            </summary>
            {showInputs &&
              draft.steps.map((source, index) => {
                const selected = step.inputs.includes(source.id)
                if (!selected && !canConnect(draft, source.id, step.id)) {
                  return null
                }
                const name =
                  source.kind === 'agent'
                    ? bots.find((b) => b.id === source.bot_id)?.display_name
                    : label(source.kind)
                return (
                  <label
                    className="check"
                    key={source.id}
                    title={source.kind === 'agent' ? source.instruction : undefined}
                  >
                    <input
                      type="checkbox"
                      checked={selected}
                      onChange={() => update({ steps: toggleInput(draft.steps, source.id, step.id) })}
                    />
                    <span className="truncate min-w-0">
                      {index + 1} · {name}
                      {source.kind === 'agent' && source.instruction.trim()
                        ? ' · ' + source.instruction
                        : ''}
                    </span>
                  </label>
                )
              })}
            <p>
              {step.inputs.length > 1
                ? 'Waits for every selected step. Results arrive in the order shown above.'
                : 'Select the steps that supply this input.'}
            </p>
          </details>
        )}
        {step.kind === 'agent' && (
          <>
            <label>
              Task
              <textarea
                placeholder="Find the top five stories from the past day. Include a link to each one."
                required
                value={step.instruction}
                rows={5}
                maxLength={4000}
                onChange={(e) => replace({ ...step, instruction: e.target.value })}
              />
            </label>
            <div className="flex items-center gap-2">
              {bot && <Portrait bot={bot} size={38} />}
              <select
                aria-label="Choose bot"
                value={step.bot_id}
                onChange={(e) => replace({ ...step, bot_id: e.target.value })}
              >
                {bots.map((b) => (
                  <option key={b.id} value={b.id}>
                    {b.display_name}
                  </option>
                ))}
              </select>
            </div>
            {bot && (
              <p className="text-xs text-muted-foreground break-words">
                {[modelName(workspace, bot), ...bot.connections.map(label)].join(' · ')}
              </p>
            )}
            {!scheduled && primary && step.bot_id !== primary.bot_id && (
              <p>
                Private triggers can only pass results to the first bot. This step will run on public
                triggers.
              </p>
            )}
            {primary === step &&
              trigger?.requires_connection &&
              !bot?.connections.includes(trigger.plugin) && (
                <p className="text-danger">Choose a bot connected to {label(trigger.plugin)}.</p>
              )}
          </>
        )}
        {step.kind === 'output' && (
          <>
            <label>
              Delivery
              <select
                value={step.delivery}
                onChange={(e) =>
                  replace({ ...step, delivery: e.target.value as OutputStep['delivery'] })
                }
              >
                {scheduled && <option value="notification">Dashboard notification</option>}
                {(reply || step.delivery === 'origin') && (
                  <option disabled={!reply} value="origin">
                    Reply where it started
                  </option>
                )}
                <option value="activity">{scheduled ? 'Activity only' : 'No automatic reply'}</option>
              </select>
            </label>
            {step.delivery === 'notification' ? (
              <>
                <label>
                  Notification title
                  <input
                    placeholder={draft.title || 'Morning brief'}
                    value={step.title}
                    maxLength={300}
                    onChange={(e) => replace({ ...step, title: e.target.value })}
                  />
                </label>
                <p>The workflow creator gets the result in their Tanuki inbox.</p>
              </>
            ) : (
              <p>
                {step.delivery === 'origin'
                  ? 'Send the bot’s response back to the conversation.'
                  : scheduled
                    ? 'Track the run in Activity. No notification will be sent.'
                    : 'To send the result elsewhere, describe where to send it in the task and connect the right tools.'}
              </p>
            )}
          </>
        )}
      </div>
      {(id === 'agent' || (id === 'trigger' && (scheduled || !primary))) && (
        <footer className="flex gap-1 border-t p-2 nodrag nopan">
          <Button
            disabled={full}
            variant="ghost"
            size="sm"
            onClick={() => add('agent', step)}
            aria-label={'Add agent after step ' + number}
          >
            <Plus />
            Agent
          </Button>
          {id === 'agent' && (
            <Button
              disabled={full}
              variant="ghost"
              size="sm"
              onClick={() => add('output', step)}
              aria-label={'Add output after step ' + number}
            >
              <Plus />
              Output
            </Button>
          )}
        </footer>
      )}
    </section>
  )
}
