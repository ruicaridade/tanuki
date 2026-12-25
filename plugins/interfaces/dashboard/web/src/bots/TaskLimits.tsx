import { useState } from 'react'
import { useMutation, useQuery } from '@tanstack/react-query'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { Switch } from '@/components/ui/switch'
import { botPath, client, request, type Bot } from '../api'
import { ListSkeleton } from '../ui/Loading'
import { Notice } from '../ui/Notice'

type Limits = {
  per_request: number
  at_once: number
  budget_usd: string
  allow_changes: boolean
  require_checks: boolean
}

const Form = ({
  limits,
  pending,
  save,
}: {
  limits: Limits
  pending: boolean
  save: (limits: Limits) => void
}) => {
  const [draft, setDraft] = useState({
    per_request: String(limits.per_request),
    at_once: String(limits.at_once),
    budget_usd: limits.budget_usd,
    allow_changes: limits.allow_changes,
    require_checks: limits.require_checks,
  })
  const next = {
    ...draft,
    per_request: Number(draft.per_request),
    at_once: Number(draft.at_once),
  }
  const changed =
    next.per_request !== limits.per_request ||
    next.at_once !== limits.at_once ||
    Number(next.budget_usd) !== Number(limits.budget_usd) ||
    next.allow_changes !== limits.allow_changes ||
    next.require_checks !== limits.require_checks
  return (
    <form
      className="grid gap-4"
      onSubmit={(event) => {
        event.preventDefault()
        save(next)
      }}
    >
      <div className="grid gap-3 @lg:grid-cols-3">
        <Label className="grid content-start gap-2">
          Tasks per request
          <Input
            type="number"
            inputMode="numeric"
            min={1}
            max={200}
            required
            value={draft.per_request}
            onChange={(event) => setDraft({ ...draft, per_request: event.target.value })}
          />
        </Label>
        <Label className="grid content-start gap-2">
          Running at once
          <Input
            type="number"
            inputMode="numeric"
            min={1}
            max={50}
            required
            value={draft.at_once}
            onChange={(event) => setDraft({ ...draft, at_once: event.target.value })}
          />
        </Label>
        <Label className="grid content-start gap-2">
          Budget per request ($)
          <Input
            type="number"
            inputMode="decimal"
            min={0.01}
            step={0.01}
            required
            value={draft.budget_usd}
            onChange={(event) => setDraft({ ...draft, budget_usd: event.target.value })}
          />
        </Label>
      </div>
      <Label className="flex items-start gap-3">
        <Switch
          checked={draft.allow_changes}
          onCheckedChange={(checked) => setDraft({ ...draft, allow_changes: checked })}
        />
        <span className="grid gap-1">
          Let copies change things
          <span className="font-normal leading-relaxed text-muted-foreground">
            Off, copies only use tools that look things up. On, they can use every plugin tool allowed
            below. Teammates always use their own permissions.
          </span>
        </span>
      </Label>
      <Label className="flex items-start gap-3">
        <Switch
          checked={draft.require_checks}
          onCheckedChange={(checked) => setDraft({ ...draft, require_checks: checked })}
        />
        <span className="grid gap-1">
          Check every task
          <span className="font-normal leading-relaxed text-muted-foreground">
            Off, the bot can skip the check of a task when it gives a reason. On, a teammate or a fresh
            copy checks every result. Each check counts as a task.
          </span>
        </span>
      </Label>
      <Button className="justify-self-start" disabled={pending || !changed}>
        Save limits
      </Button>
    </form>
  )
}

export const TaskLimits = ({ bot }: { bot: Bot }) => {
  const url = botPath(bot) + '/controls/tasks'
  const queryKey = ['task-limits', bot.id]
  const limits = useQuery({ queryKey, queryFn: () => request<Limits>(url) })
  const update = useMutation({
    mutationFn: (next: Limits) => request<Limits>(url, 'PUT', next),
    onSuccess: (saved) => client.setQueryData(queryKey, saved),
  })
  return (
    <section className="grid gap-4 rounded-xl border bg-card p-4">
      <div>
        <h3 className="font-semibold">Delegated work</h3>
        <div className="mt-1 grid gap-2 text-sm leading-relaxed text-muted-foreground">
          <p>
            These limits apply to each request {bot.display_name} hands out, whether to copies of itself
            or to teams it leads. Teammates’ questions and checks count too. Each teammate’s own spending
            limits still apply.
          </p>
          <p>
            When the budget runs out, running tasks finish and no new ones start. Models without a known
            price count as $0.
          </p>
        </div>
      </div>
      {(limits.error || update.error) && <Notice error={limits.error ?? update.error} />}
      {limits.isPending && <ListSkeleton label="task limits" />}
      {limits.data && (
        <Form
          key={JSON.stringify(limits.data)}
          limits={limits.data}
          pending={update.isPending}
          save={(next) => update.mutate(next)}
        />
      )}
    </section>
  )
}
