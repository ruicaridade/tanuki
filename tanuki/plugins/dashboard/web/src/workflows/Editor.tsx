import { lazy, Suspense, useEffect, useState } from 'react'
import { useMutation } from '@tanstack/react-query'
import { ArrowLeft, Check, Play, Workflow as Flow, List } from 'lucide-react'
import { base, botPath, client, request, keys, type Workspace, type Workflow, dateTime } from '../api'
import { go, href } from '../navigation'
import { Button } from '../ui/Button'
import { Notice } from '../ui/Notice'
import { Step } from './Step'
import { draftFor, defaultPositions, serialize, schedule, run, type Draft } from './workflow'
import './editor.css'
const Canvas = lazy(() => import('./Canvas').then((m) => ({ default: m.Canvas })))
type Props = { workspace: Workspace; workflow?: Workflow }
export const Editor = ({ workspace, workflow }: Props) => {
  const [draft, setDraft] = useState(() => draftFor(workspace, workflow))
  const [positions, move] = useState(workflow?.layout?.positions ?? defaultPositions)
  const [edges, connect] = useState(['start', 'finish'])
  const [list, setList] = useState(() => matchMedia('(max-width: 820px)').matches)
  const update = (changes: Partial<Draft>) => setDraft((previous) => ({ ...previous, ...changes }))
  const bot = workspace.bots.find((b) => b.id === draft.botId)
  const trigger = workspace.triggers.find((t) => t.event_type === draft.trigger)
  const save = useMutation({
    mutationFn: async () => {
      if (!bot || !trigger) {
        throw new Error('Choose a bot and an available trigger.')
      }
      if (edges.length !== 2) {
        throw new Error('Connect the three steps before saving.')
      }
      if (!draft.title.trim() || !draft.instruction.trim()) {
        throw new Error('Give your workflow a name and describe the task.')
      }
      if (trigger.requires_connection && !bot.connections.includes(trigger.plugin)) {
        throw new Error('The bot needs a connection to this plugin.')
      }
      return request<Workflow>(
        base + botPath(bot) + '/workflows',
        'POST',
        serialize(draft, positions, workflow),
      )
    },
    onSuccess: async () => {
      await client.invalidateQueries({ queryKey: keys.workflows })
      go('workflows')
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
  const dirty =
    edges.length !== 2 ||
    JSON.stringify(draft) !== JSON.stringify(draftFor(workspace, workflow)) ||
    positions.join() !== (workflow?.layout?.positions ?? defaultPositions).join()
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
    document.addEventListener('click', guard, true)
    window.addEventListener('beforeunload', warn)
    return () => {
      document.removeEventListener('click', guard, true)
      window.removeEventListener('beforeunload', warn)
    }
  }, [dirty, save.isSuccess])
  const props = { workspace, draft, update, existing: !!workflow }
  return (
    <>
      <div className="editor-bar">
        <Button
          size="smallIcon"
          variant="ghost"
          aria-label="Back to workflows"
          onClick={() => {
            if (!dirty || confirm('Discard unsaved changes?')) {
              go('workflows')
            }
          }}
        >
          <ArrowLeft />
        </Button>
        <h1 className="sr-only">Workflow editor</h1>
        <input
          maxLength={90}
          aria-label="Workflow name"
          value={draft.title}
          onFocus={(e) => e.target.select()}
          onChange={(e) => update({ title: e.target.value })}
        />
        <div className="flex gap-2 items-center ml-auto">
          <Button size="sm" variant="outline" onClick={() => setList(!list)}>
            {list ? (
              <>
                <Flow />
                Canvas
              </>
            ) : (
              <>
                <List />
                List
              </>
            )}
          </Button>
          {workflow && draft.trigger === schedule && (
            <Button
              variant="outline"
              size="sm"
              title={dirty ? 'Save changes before running' : 'Run this schedule now'}
              disabled={dirty || execute.isPending}
              onClick={() => execute.mutate()}
            >
              <Play />
              Run now
            </Button>
          )}
          <Button size="sm" onClick={() => save.mutate()} disabled={save.isPending}>
            <Check />
            {save.isPending ? 'Saving…' : 'Save workflow'}
          </Button>
        </div>
      </div>
      {(save.error || execute.error) && <Notice error={save.error ?? execute.error} />}
      {execute.isSuccess && (
        <p role="status" className="px-5 py-2">
          Run queued.{' '}
          <a className="text-primary underline" href={href('activity', 'turns', draft.botId)}>
            Follow in Activity
          </a>
        </p>
      )}
      {workflow?.subscription.expires_at && (
        <p className="px-5 py-2">Expires {dateTime(workflow.subscription.expires_at)}</p>
      )}
      {edges.length !== 2 && (
        <Button variant="secondary" onClick={() => connect(['start', 'finish'])}>
          Reconnect all steps to save
        </Button>
      )}
      {list ? (
        <div className="step-list">
          {['trigger', 'agent', 'output'].map((id) => (
            <Step key={id} id={id} {...props} />
          ))}
        </div>
      ) : (
        <div className="canvas">
          <Suspense fallback={<Notice loading />}>
            <Canvas {...props} positions={positions} move={move} edges={edges} connect={connect} />
          </Suspense>
        </div>
      )}
    </>
  )
}
