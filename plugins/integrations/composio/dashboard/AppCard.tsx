import { useMutation } from '@tanstack/react-query'
import { type Bot } from '@/api'
import { Button } from '@/components/ui/button'
import { SelectItem } from '@/components/ui/select'
import { Notice } from '@/ui/Notice'
import { SelectField } from '@/ui/SelectField'
import { createLink, ruleName, setRules, type App, type Decision } from './api'

const choices: Record<Decision, string> = {
  allow: 'Allow',
  approval: 'Ask for approval',
  deny: 'Deny',
}

type RuleProps = {
  title: string
  description?: string
  value: Decision
  disabled: boolean
  change: (decision: Decision) => void
  clear?: () => void
}

const Rule = ({ title, description, value, disabled, change, clear }: RuleProps) => (
  <div className="flex flex-wrap items-center gap-3 border-t px-4 py-3">
    <div className="min-w-0 flex-1 basis-60">
      <p className="text-sm font-medium break-all">{title}</p>
      {description && <p className="mt-1 text-sm text-muted-foreground">{description}</p>}
    </div>
    <SelectField
      aria-label={title + ' rule'}
      className="w-48 max-w-full"
      disabled={disabled}
      value={value}
      onValueChange={(decision) => change(decision as Decision)}
    >
      {Object.entries(choices).map(([decision, label]) => (
        <SelectItem key={decision} value={decision}>
          {label}
        </SelectItem>
      ))}
    </SelectField>
    {clear && (
      <Button size="sm" variant="ghost" disabled={disabled} onClick={clear}>
        Clear
      </Button>
    )}
  </div>
)

type Props = { bot: Bot; app: App; mayConnect: boolean }

export const AppCard = ({ bot, app: { rules, accounts, problem }, mayConnect }: Props) => {
  const { app, reads, writes, tools } = rules
  const update = useMutation({
    mutationFn: (changes: Record<string, Decision | null>) => setRules(bot, changes),
  })
  const link = useMutation({ mutationFn: () => createLink(bot, app) })
  const set = (rule: string, decision: Decision | null) =>
    update.mutate({ [ruleName(app, rule)]: decision })
  const names = accounts.map(({ id, name }) => name ?? id).join(', ')

  return (
    <section className="min-w-0 rounded-xl border bg-card">
      <div className="flex flex-wrap items-center gap-3 p-4">
        <div className="min-w-0 flex-1 basis-60">
          <h4 className="font-semibold break-all">{app}</h4>
          <p className="mt-1 text-sm break-words text-muted-foreground">
            {problem ?? (names ? 'Signed in as ' + names : 'No account is signed in')}
          </p>
        </div>
        {mayConnect && !link.data && (
          <Button size="sm" variant="outline" disabled={link.isPending} onClick={() => link.mutate()}>
            Connect an account
          </Button>
        )}
        {link.data && (
          <Button size="sm" asChild>
            <a href={link.data.url} target="_blank" rel="noreferrer" onClick={() => link.reset()}>
              Sign in with Composio
            </a>
          </Button>
        )}
        <Button
          size="sm"
          variant="ghost"
          disabled={update.isPending}
          onClick={() =>
            update.mutate(
              Object.fromEntries(
                ['read', 'write', ...Object.keys(tools)].map((rule) => [ruleName(app, rule), null]),
              ),
            )
          }
        >
          Remove
        </Button>
      </div>
      {(update.error || link.error) && (
        <div className="px-4 pb-4">
          <Notice error={update.error ?? link.error} />
        </div>
      )}
      <Rule
        title="Reads"
        description="Tools that Composio marks as only reading."
        value={reads}
        disabled={update.isPending}
        change={(decision) => set('read', decision)}
      />
      <Rule
        title="Everything else"
        description="Tools that change something. A tool that Composio doesn’t mark always asks, unless you allow it by name."
        value={writes}
        disabled={update.isPending}
        change={(decision) => set('write', decision)}
      />
      {Object.entries(tools).map(([tool, decision]) => (
        <Rule
          key={tool}
          title={tool}
          value={decision}
          disabled={update.isPending}
          change={(next) => set(tool, next)}
          clear={() => set(tool, null)}
        />
      ))}
    </section>
  )
}
