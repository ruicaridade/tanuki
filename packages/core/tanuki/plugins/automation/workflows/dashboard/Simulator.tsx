import { useState } from 'react'
import { useMutation } from '@tanstack/react-query'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Notice } from '@/ui/Notice'
import { base, request, type WorkflowStep } from './api'

type Preview = {
  runs: { name: string; ran: string[]; skipped: string[]; blocked: string[]; outputs: string[] }[]
  errors: string[]
}

export const Simulator = ({ steps }: { steps: WorkflowStep[] }) => {
  const [values, setValues] = useState<Record<string, string>>({})
  const [blocked, setBlocked] = useState<string[]>([])
  const sources = steps.filter((s) => s.kind !== 'trigger')
  const key = JSON.stringify({ steps, values, blocked })
  const preview = useMutation({
    mutationFn: async (automatic: boolean) => {
      const results = Object.fromEntries(sources.map((s) => [s.id, { text: values[s.id] ?? '' }]))
      const response = await request<Preview>(base + '/workflows/simulate', 'POST', {
        graph: { steps },
        cases: automatic
          ? []
          : [
              {
                name: 'Custom',
                results,
                blocked: blocked.filter((id) => sources.some((s) => s.id === id)),
              },
            ],
      })
      return { key, response }
    },
  })
  const output = preview.data?.key === key ? preview.data.response : undefined
  return (
    <section
      aria-label="Workflow simulation"
      className="max-h-80 overflow-auto border-b bg-muted/30 px-5 py-4 text-sm"
    >
      <p>
        Preview routing without calling agents, running code or sending messages. Enter sample results or
        try automatic examples.
      </p>
      <div className="my-3 grid gap-2 md:grid-cols-2">
        {sources.map((step) => (
          <div key={step.id} className="flex items-center gap-2">
            <label className="flex flex-1 items-center gap-2">
              <span className="max-w-40 truncate">{step.id}</span>
              <Input
                value={values[step.id] ?? ''}
                disabled={blocked.includes(step.id)}
                placeholder="Sample text result"
                onChange={(e) => setValues({ ...values, [step.id]: e.target.value })}
              />
            </label>
            <label className="flex gap-1">
              <input
                type="checkbox"
                checked={blocked.includes(step.id)}
                onChange={(e) =>
                  setBlocked(
                    e.target.checked ? [...blocked, step.id] : blocked.filter((id) => id !== step.id),
                  )
                }
              />
              Blocked
            </label>
          </div>
        ))}
      </div>
      <div className="flex gap-2">
        <Button size="sm" disabled={preview.isPending} onClick={() => preview.mutate(false)}>
          Try these results
        </Button>
        <Button
          size="sm"
          variant="outline"
          disabled={preview.isPending}
          onClick={() => preview.mutate(true)}
        >
          Automatic examples
        </Button>
      </div>
      {preview.error && <Notice error={preview.error} />}
      {output && (
        <div role="status" className="mt-3 space-y-2">
          {output.errors.map((message) => (
            <p key={message} className="text-destructive">
              {message}
            </p>
          ))}
          {output.runs.map((run) => (
            <div className="break-words" key={run.name}>
              <strong>{run.name}</strong> · Outputs {run.outputs.join(', ') || 'none'}
              <p className="text-muted-foreground">
                Ran {run.ran.join(', ') || 'none'} · Skipped {run.skipped.join(', ') || 'none'} · Blocked{' '}
                {run.blocked.join(', ') || 'none'}
              </p>
            </div>
          ))}
        </div>
      )}
    </section>
  )
}
