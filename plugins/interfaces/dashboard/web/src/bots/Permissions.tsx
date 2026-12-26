import { useState } from 'react'
import { useMutation, useQuery } from '@tanstack/react-query'
import { ChevronRight } from 'lucide-react'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { SelectItem } from '@/components/ui/select'
import { botPath, client, dateTime, label, request, type Bot } from '../api'
import { Notice } from '../ui/Notice'
import { SearchInput } from '../ui/SearchInput'
import { SettingsCard } from '../ui/Settings'
import { SelectField } from '../ui/SelectField'
import { ListSkeleton } from '../ui/Loading'
import { TaskLimits } from './TaskLimits'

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
  return (
    <details className="mt-2 text-xs">
      <summary className="cursor-pointer text-muted-foreground">
        Bot limits ({tool.bot_constraints.length})
      </summary>
      <div className="mt-2 grid gap-2">
        {tool.bot_constraints.map((rule, index) => (
          <div key={index} className="flex items-center gap-2">
            <span className="min-w-0 flex-1 break-all">
              {rule.argument} {rule.values && 'limited to ' + (rule.values.join(', ') || 'no values')}{' '}
              {rule.prefix && 'must start with ' + rule.prefix}
            </span>
            <Button
              type="button"
              size="sm"
              variant="outline"
              disabled={pending}
              onClick={() => save(tool.bot_constraints.filter((_, i) => i !== index))}
            >
              Remove
            </Button>
          </div>
        ))}
        <p className="text-muted-foreground">
          Every limit must match a top-level text argument. Missing arguments block the call.
        </p>
        <Input
          aria-label="Argument name"
          placeholder="Argument name"
          value={argument}
          onChange={(event) => setArgument(event.target.value)}
        />
        <SelectField aria-label="Match rule" value={match} onValueChange={setMatch}>
          <SelectItem value="values">Is one of</SelectItem>
          <SelectItem value="prefix">Starts with</SelectItem>
        </SelectField>
        <Input
          aria-label="Allowed values or prefix"
          placeholder={match === 'prefix' ? 'Prefix' : 'Allowed values separated by commas'}
          value={value}
          onChange={(event) => setValue(event.target.value)}
        />
        <Button
          type="button"
          size="sm"
          variant="outline"
          disabled={pending || !argument.trim() || (match === 'prefix' ? !value.trim() : !values.length)}
          onClick={add}
        >
          Add limit
        </Button>
      </div>
    </details>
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
  const url = botPath(bot) + '/permissions'
  const queryKey = ['permissions', bot.id]
  const permissions = useQuery({ queryKey, queryFn: () => request<Permission[]>(url) })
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
    onSuccess: () =>
      Promise.all([
        client.invalidateQueries({ queryKey }),
        client.invalidateQueries({ queryKey: ['approvals', bot.id] }),
      ]),
  })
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
  return (
    <div className="grid gap-9">
      <Approvals bot={bot} />
      <TaskLimits bot={bot} />
      <section className="grid gap-4">
        <div>
          <h3 className="text-base">Tool permissions</h3>
          <p className="mt-1 text-sm leading-relaxed text-muted-foreground">
            Plugin tools start denied and Tanuki’s own tools start allowed. Choose what{' '}
            {bot.display_name} can use. Connection limits and participant access still apply. Tools that
            need approval are available only in managed turns. The people in the conversation confirm
            each use of a tool marked “Asks first”. Only an owner approves a tool set to “Ask for
            approval”.
          </p>
        </div>
        <SearchInput
          aria-label="Filter tools"
          placeholder="Search plugins and tools…"
          value={search}
          onChange={(event) => setSearch(event.target.value)}
        />
        {(permissions.error || update.error) && <Notice error={permissions.error ?? update.error} />}
        {permissions.isPending && <ListSkeleton label="tool permissions" />}
        {permissions.data && !groups.size && (
          <Notice>{term ? 'No matching tools.' : 'No plugins have declared tools for this bot.'}</Notice>
        )}
        {groups.size > 0 && (
          <SettingsCard>
            {[...groups]
              .sort(([a], [b]) => a.localeCompare(b))
              .map(([plugin, tools]) => (
                <details key={plugin} className="group min-w-0" open={term ? true : undefined}>
                  <summary className="flex cursor-pointer min-h-12 list-none items-center gap-2 px-4 text-sm">
                    <ChevronRight className="size-3.5 text-muted-foreground transition-transform group-open:rotate-90" />
                    <span className="font-medium">{label(plugin)}</span>
                    <span className="ml-auto text-muted-foreground">
                      {tools.length} {tools.length === 1 ? 'tool' : 'tools'}
                    </span>
                  </summary>
                  {tools.map((tool) => (
                    <div
                      key={tool.name}
                      className="flex flex-wrap items-center gap-3 border-t px-4 py-3"
                    >
                      <div className="min-w-0 flex-1 basis-60">
                        <div className="flex flex-wrap items-center gap-2">
                          <span className="break-all font-mono text-xs font-semibold">{tool.name}</span>
                          {tool.server && <Badge variant="secondary">MCP</Badge>}
                          {tool.confirm && <Badge variant="secondary">Asks first</Badge>}
                          {tool.level !== 'use' && (
                            <Badge variant="secondary">{label(tool.level)} access</Badge>
                          )}
                        </div>
                        {tool.description && (
                          <p className="mt-1 text-sm text-muted-foreground">{tool.description}</p>
                        )}
                        {Object.entries(tool.enforced).map(([key, value]) => (
                          <p className="mt-1 text-xs text-muted-foreground" key={key}>
                            {label(key)} fixed to {String(value)}
                          </p>
                        ))}
                        {tool.constraints.map((rule, index) => (
                          <p className="mt-1 text-xs text-muted-foreground" key={index}>
                            {label(rule.argument)}{' '}
                            {rule.values && 'limited to ' + rule.values.join(', ')}{' '}
                            {rule.prefix && 'must start with ' + rule.prefix}
                          </p>
                        ))}
                        <Limits
                          key={JSON.stringify(tool.bot_constraints)}
                          tool={tool}
                          pending={update.isPending}
                          save={(constraints) =>
                            update.mutate({ name: tool.name, decision: tool.decision, constraints })
                          }
                        />
                      </div>
                      <SelectField
                        aria-label={tool.name + ' permission'}
                        className="w-56 max-w-full"
                        disabled={update.isPending}
                        value={tool.decision}
                        onValueChange={(decision) => update.mutate({ name: tool.name, decision })}
                      >
                        {Object.entries(choices).map(([value, title]) => (
                          <SelectItem key={value} value={value}>
                            {title}
                            {value === tool.default ? ' (suggested)' : ''}
                          </SelectItem>
                        ))}
                      </SelectField>
                    </div>
                  ))}
                </details>
              ))}
          </SettingsCard>
        )}
      </section>
    </div>
  )
}
