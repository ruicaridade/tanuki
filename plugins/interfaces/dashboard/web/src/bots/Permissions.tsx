import { lazy, Suspense, useId, useState } from 'react'
import { useMutation, useQuery } from '@tanstack/react-query'
import { ChevronRight, X } from 'lucide-react'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { SelectItem } from '@/components/ui/select'
import { cn } from '@/lib/utils'
import { botPath, client, dateTime, label, request, type Bot } from '../api'
import { Notice } from '../ui/Notice'
import { SearchInput } from '../ui/SearchInput'
import { SettingsCard } from '../ui/Settings'
import { SelectField } from '../ui/SelectField'
import { ListSkeleton } from '../ui/Loading'
import { TaskLimits } from './TaskLimits'

const Dialog = lazy(() => import('../ui/Dialog').then((m) => ({ default: m.Dialog })))
const choices = { allow: 'Allow', approval: 'Ask for approval', deny: 'Deny' }
type Decision = keyof typeof choices
type Rule = { argument: string; values: string[] | null; prefix: string | null }
type Permission = {
  name: string
  description: string
  plugin: string
  server: string | null
  level: string
  confirm: boolean
  default: Decision
  decision: Decision
  bot_constraints: Rule[]
  enforced: Record<string, string | boolean>
  constraints: Rule[]
}
type Approval = { id: string; tool: string; arguments: string; expires_at: string; may_allow: boolean }

const Limits = ({
  tool,
  pending,
  save,
}: {
  tool: Permission
  pending: boolean
  save: (rules: Rule[]) => void
}) => {
  const [argument, setArgument] = useState('')
  const [match, setMatch] = useState('values')
  const [value, setValue] = useState('')
  const values = value
    .split(',')
    .map((item) => item.trim())
    .filter(Boolean)
  const add = () => {
    save([
      ...tool.bot_constraints,
      {
        argument: argument.trim(),
        values: match === 'values' ? values : null,
        prefix: match === 'prefix' ? value.trim() : null,
      },
    ])
  }
  const ready = argument.trim() && (match === 'prefix' ? value.trim() : values.length)
  return (
    <div className="grid gap-2">
      {tool.bot_constraints.map((rule, index) => (
        <div key={index} className="flex min-h-7 items-center gap-2 text-sm">
          <span className="min-w-0 flex-1 wrap-anywhere">
            <span className="font-mono text-xs font-semibold">{rule.argument}</span>{' '}
            <span className="text-muted-foreground">{rule.values ? 'is one of' : 'starts with'}</span>{' '}
            {rule.values ? rule.values.join(', ') || 'nothing' : rule.prefix}
          </span>
          <Button
            type="button"
            size="icon-sm"
            variant="ghost"
            aria-label={'Remove limit on ' + rule.argument}
            disabled={pending}
            onClick={() => save(tool.bot_constraints.filter((_, i) => i !== index))}
          >
            <X />
          </Button>
        </div>
      ))}
      <form
        className="grid gap-2 sm:grid-cols-[minmax(0,1fr)_8rem_minmax(0,1.5fr)_auto]"
        onSubmit={(event) => {
          event.preventDefault()
          if (ready && !pending) {
            add()
          }
        }}
      >
        <Input
          aria-label="Argument name"
          placeholder="Argument"
          value={argument}
          onChange={(event) => setArgument(event.target.value)}
        />
        <SelectField aria-label="Match rule" value={match} onValueChange={setMatch}>
          <SelectItem value="values">is one of</SelectItem>
          <SelectItem value="prefix">starts with</SelectItem>
        </SelectField>
        <Input
          aria-label="Allowed values or prefix"
          placeholder={match === 'prefix' ? 'Text' : 'Values, separated by commas'}
          value={value}
          onChange={(event) => setValue(event.target.value)}
        />
        <Button variant="outline" disabled={pending || !ready}>
          Add
        </Button>
      </form>
    </div>
  )
}

const ToolRow = ({
  tool,
  pending,
  change,
}: {
  tool: Permission
  pending: boolean
  change: (decision: string, constraints?: Rule[]) => void
}) => {
  const [open, setOpen] = useState<'instructions' | 'limits'>()
  const panelId = useId()
  const count = tool.bot_constraints.length
  const toggle = (panel: 'instructions' | 'limits', title: string) => (
    <button
      type="button"
      aria-expanded={open === panel}
      aria-controls={panelId}
      className="flex items-center gap-1 rounded-sm hover:text-foreground aria-expanded:text-foreground"
      onClick={() => setOpen(open === panel ? undefined : panel)}
    >
      <ChevronRight className={cn('size-3 transition-transform', open === panel && 'rotate-90')} />
      {title}
    </button>
  )
  return (
    <div className="grid gap-3 border-t px-4 py-3">
      <div className="flex flex-wrap items-center gap-3">
        <div className="min-w-0 flex-1 basis-60">
          <div className="flex flex-wrap items-center gap-2">
            <span className="break-all font-mono text-xs font-semibold">{tool.name}</span>
            {tool.server && <Badge variant="secondary">MCP</Badge>}
            {tool.confirm && <Badge variant="secondary">Asks in chat first</Badge>}
            {tool.level !== 'use' && <Badge variant="secondary">{label(tool.level)} access</Badge>}
          </div>
          {Object.entries(tool.enforced).map(([key, value]) => (
            <p className="mt-1 text-xs text-muted-foreground" key={key}>
              {label(key)} fixed to {String(value)}
            </p>
          ))}
          {tool.constraints.map((rule, index) => (
            <p className="mt-1 text-xs text-muted-foreground" key={index}>
              {label(rule.argument)} {rule.values && 'limited to ' + rule.values.join(', ')}{' '}
              {rule.prefix && 'must start with ' + rule.prefix}
            </p>
          ))}
          <div className="mt-2 flex flex-wrap gap-x-4 gap-y-1 text-xs text-muted-foreground">
            {tool.description && toggle('instructions', 'Instructions for the bot')}
            {toggle('limits', count ? `Limits (${count})` : 'Limits')}
          </div>
        </div>
        <SelectField
          aria-label={tool.name + ' permission'}
          className="w-56 max-w-full"
          disabled={pending}
          value={tool.decision}
          onValueChange={(decision) => change(decision)}
        >
          {Object.entries(choices).map(([value, title]) => (
            <SelectItem
              key={value}
              value={value}
              hint={value === 'approval' ? 'An owner approves each use' : undefined}
            >
              {title}
              {value === tool.default ? ' (suggested)' : ''}
            </SelectItem>
          ))}
        </SelectField>
      </div>
      <div id={panelId} hidden={!open}>
        {open === 'instructions' && (
          <p className="max-w-prose text-xs leading-relaxed wrap-anywhere text-muted-foreground">
            {tool.description}
          </p>
        )}
        {open === 'limits' && (
          <Limits
            key={JSON.stringify(tool.bot_constraints)}
            tool={tool}
            pending={pending}
            save={(constraints) => change(tool.decision, constraints)}
          />
        )}
      </div>
    </div>
  )
}

type Decisions = Record<string, Decision>

const DecideAll = ({
  name,
  tools,
  pending,
  decide,
}: {
  name: string
  tools: Permission[]
  pending: boolean
  decide: (decisions: Decisions) => void
}) => {
  const shared = tools.every((tool) => tool.decision === tools[0]?.decision)
  return (
    <SelectField
      aria-label={name}
      className="w-40"
      placeholder="Mixed"
      disabled={pending}
      value={shared ? (tools[0]?.decision ?? '') : ''}
      onValueChange={(value) =>
        decide(
          Object.fromEntries(
            tools.map((tool) => [tool.name, value === 'suggested' ? tool.default : (value as Decision)]),
          ),
        )
      }
    >
      {Object.entries(choices).map(([value, title]) => (
        <SelectItem key={value} value={value}>
          {title}
        </SelectItem>
      ))}
      <SelectItem value="suggested">Use suggested</SelectItem>
    </SelectField>
  )
}

export const Approvals = ({ bot, empty }: { bot: Bot; empty?: string }) => {
  const url = botPath(bot) + '/approvals'
  const queryKey = ['approvals', bot.id]
  const pending = useQuery({ queryKey, queryFn: () => request<Approval[]>(url), refetchInterval: 15000 })
  const review = useMutation({
    mutationFn: ({
      id,
      approved,
      always = false,
    }: {
      id: string
      approved: boolean
      always?: boolean
    }) => request(url + '/' + id, 'PUT', { approved, always }),
    onSettled: () =>
      Promise.all([
        client.invalidateQueries({ queryKey }),
        client.invalidateQueries({ queryKey: ['permissions', bot.id] }),
      ]),
  })
  return (
    <>
      {(pending.error || review.error) && <Notice error={pending.error ?? review.error} />}
      {empty && pending.isPending && <ListSkeleton label="approvals" />}
      {empty && pending.data?.length === 0 && <Notice>{empty}</Notice>}
      {pending.data?.map((item) => (
        <section className="grid min-w-0 gap-3 rounded-xl border bg-card p-4" key={item.id}>
          <div>
            <h3 className="font-semibold break-words">{label(item.tool)}</h3>
            <p className="text-sm text-muted-foreground">
              Waiting for approval until {dateTime(item.expires_at)}
            </p>
          </div>
          <pre className="max-h-52 overflow-auto whitespace-pre-wrap break-all rounded-lg border bg-muted p-3 text-xs">
            {item.arguments}
          </pre>
          <div className="flex flex-wrap gap-2">
            <Button
              size="sm"
              disabled={review.isPending}
              onClick={() => review.mutate({ id: item.id, approved: true })}
            >
              Approve once
            </Button>
            {item.may_allow && (
              <Button
                size="sm"
                variant="outline"
                disabled={review.isPending}
                onClick={() => review.mutate({ id: item.id, approved: true, always: true })}
              >
                Always allow this tool
              </Button>
            )}
            <Button
              size="sm"
              variant="outline"
              disabled={review.isPending}
              onClick={() => review.mutate({ id: item.id, approved: false })}
            >
              Reject
            </Button>
          </div>
        </section>
      ))}
    </>
  )
}

export const Permissions = ({ bot }: { bot: Bot }) => {
  const [search, setSearch] = useState('')
  const [allowing, setAllowing] = useState<Decisions>()
  const url = botPath(bot) + '/permissions'
  const queryKey = ['permissions', bot.id]
  const permissions = useQuery({ queryKey, queryFn: () => request<Permission[]>(url) })
  const refresh = () =>
    Promise.all([
      client.invalidateQueries({ queryKey }),
      client.invalidateQueries({ queryKey: ['approvals', bot.id] }),
    ])
  const update = useMutation({
    mutationFn: ({
      name,
      decision,
      constraints,
    }: {
      name: string
      decision: string
      constraints?: Rule[]
    }) => request(url + '/' + encodeURIComponent(name), 'PUT', { decision, constraints }),
    onSuccess: refresh,
  })
  const decideAll = useMutation({
    mutationFn: (decisions: Decisions) => request(url, 'PATCH', { decisions }),
    onSuccess: refresh,
  })
  const pending = update.isPending || decideAll.isPending
  const error = permissions.error ?? update.error ?? decideAll.error
  const groups = new Map<string, Permission[]>()
  const term = search.trim().toLowerCase()
  for (const tool of permissions.data ?? []) {
    if (
      ![tool.name, label(tool.name), label(tool.plugin), tool.description].some((value) =>
        value.toLowerCase().includes(term),
      )
    ) {
      continue
    }
    const group = groups.get(tool.plugin) ?? []
    group.push(tool)
    groups.set(tool.plugin, group)
  }
  const shown = [...groups.values()].flat()
  const count = shown.length + (shown.length === 1 ? ' tool' : ' tools')
  return (
    <div className="grid gap-9">
      <Approvals bot={bot} />
      <TaskLimits bot={bot} />
      <section className="grid gap-4">
        <div>
          <h3 className="text-base">Tool permissions</h3>
          <p className="mt-1 text-sm leading-relaxed text-muted-foreground">
            Choose what {bot.display_name} can use.
          </p>
        </div>
        <SearchInput
          aria-label="Filter tools"
          placeholder="Search plugins and tools…"
          value={search}
          onChange={(event) => setSearch(event.target.value)}
        />
        {shown.length > 0 && (
          <div className="flex items-center justify-between gap-3 border border-transparent pr-3 pl-4 text-sm">
            <span className="font-medium">{term ? count + ' found' : 'All ' + count}</span>
            <DecideAll
              name={(term ? 'Found' : 'All') + ' tools permission'}
              tools={shown}
              pending={pending}
              decide={(decisions) =>
                Object.values(decisions).every((decision) => decision === 'allow')
                  ? setAllowing(decisions)
                  : decideAll.mutate(decisions)
              }
            />
          </div>
        )}
        {allowing && (
          <Suspense fallback={null}>
            <Dialog
              title={'Allow ' + Object.keys(allowing).length + ' tools?'}
              onClose={() => setAllowing(undefined)}
            >
              <p className="text-muted-foreground">
                {bot.display_name} can then use them without asking an owner.
              </p>
              <div className="mt-6 flex justify-end gap-2">
                <Button type="button" variant="outline" onClick={() => setAllowing(undefined)}>
                  Cancel
                </Button>
                <Button
                  type="button"
                  onClick={() => {
                    setAllowing(undefined)
                    decideAll.mutate(allowing)
                  }}
                >
                  Allow
                </Button>
              </div>
            </Dialog>
          </Suspense>
        )}
        {error && <Notice error={error} />}
        {permissions.isPending && <ListSkeleton label="tool permissions" />}
        {permissions.data && !groups.size && (
          <Notice>{term ? 'No matching tools.' : 'No plugins have declared tools for this bot.'}</Notice>
        )}
        {groups.size > 0 && (
          <SettingsCard>
            {[...groups]
              .sort(([a], [b]) => a.localeCompare(b))
              .map(([plugin, tools]) => (
                <div key={plugin} className="relative min-w-0">
                  <details className="group" open={term ? true : undefined}>
                    <summary className="flex cursor-pointer min-h-12 list-none items-center gap-2 pr-48 pl-4 text-sm">
                      <ChevronRight className="size-3.5 text-muted-foreground transition-transform group-open:rotate-90" />
                      <span className="font-medium">{label(plugin)}</span>
                      <span className="ml-auto text-muted-foreground">
                        {tools.length} {tools.length === 1 ? 'tool' : 'tools'}
                      </span>
                    </summary>
                    {tools.map((tool) => (
                      <ToolRow
                        key={tool.name}
                        tool={tool}
                        pending={pending}
                        change={(decision, constraints) =>
                          update.mutate({ name: tool.name, decision, constraints })
                        }
                      />
                    ))}
                  </details>
                  <div className="absolute top-2 right-3">
                    <DecideAll
                      name={label(plugin) + ' permission'}
                      tools={tools}
                      pending={pending}
                      decide={(decisions) => decideAll.mutate(decisions)}
                    />
                  </div>
                </div>
              ))}
          </SettingsCard>
        )}
      </section>
    </div>
  )
}
