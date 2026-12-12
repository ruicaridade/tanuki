import { Bell, Bot as Agent, Clock, GripHorizontal, Zap } from 'lucide-react'
import { label, modelName, type Workspace } from '../api'
import { Portrait } from '../ui/Portrait'
import { available, schedule, type Draft } from './workflow'
import { Conditions } from './Conditions'
import { triggerEditor } from '../extensions/registry'
export type StepProps = {
  id: string
  workspace: Workspace
  draft: Draft
  update: (changes: Partial<Draft>) => void
  existing: boolean
}
export const Step = ({ id, workspace, draft, update, existing }: StepProps) => {
  const trigger = workspace.triggers.find((t) => t.event_type === draft.trigger)
  const TriggerEditor = trigger && triggerEditor(trigger.plugin)
  const scheduled = draft.trigger === schedule
  const bots = available(workspace)
  const bot = bots.find((b) => b.id === draft.botId)
  const Icon = id === 'trigger' ? (scheduled ? Clock : Zap) : id === 'agent' ? Agent : Bell
  return (
    <section className={'step ' + id}>
      <header className="grip">
        <span>
          <Icon size={18} />
        </span>
        <h2>{label(id)}</h2>
        <GripHorizontal className="ml-auto text-muted-foreground" size={20} />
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
                    botId: !existing && connected ? connected.id : draft.botId,
                    trigger: next,
                    conditions: [],
                    inConversation: false,
                    output: next === schedule ? 'notification' : 'none',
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
        {id === 'agent' && (
          <>
            <label>
              Task
              <textarea
                placeholder="Find the top five stories from the past day. Include a link to each one."
                required
                value={draft.instruction}
                rows={5}
                maxLength={4000}
                onChange={(e) => update({ instruction: e.target.value })}
              />
            </label>
            <div className="flex items-center gap-2">
              {bot && <Portrait bot={bot} size={38} />}
              <select
                aria-label="Choose bot"
                disabled={existing}
                value={draft.botId}
                onChange={(e) => update({ botId: e.target.value })}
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
            {trigger?.requires_connection && !bot?.connections.includes(trigger.plugin) && (
              <p className="text-danger">Choose a bot connected to {label(trigger.plugin)}.</p>
            )}
          </>
        )}
        {id === 'output' && (
          <>
            <label>
              Delivery
              <select value={draft.output} onChange={(e) => update({ output: e.target.value })}>
                {scheduled && <option value="notification">Dashboard notification</option>}
                {trigger?.reply && <option value="origin">Reply where it started</option>}
                <option value="none">{scheduled ? 'Activity only' : 'No automatic reply'}</option>
              </select>
            </label>
            {draft.output === 'notification' ? (
              <>
                <label>
                  Notification title
                  <input
                    placeholder={draft.title || 'Morning brief'}
                    value={draft.notification}
                    maxLength={300}
                    onChange={(e) => update({ notification: e.target.value })}
                  />
                </label>
                <p>The workflow creator gets the result in their Tanuki inbox.</p>
              </>
            ) : (
              <p>
                {draft.output === 'origin'
                  ? 'Send the bot’s response back to the conversation.'
                  : scheduled
                    ? 'Find each response in Activity.'
                    : 'To send the result elsewhere, describe where to send it in the task and connect the right tools.'}
              </p>
            )}
          </>
        )}
      </div>
    </section>
  )
}
