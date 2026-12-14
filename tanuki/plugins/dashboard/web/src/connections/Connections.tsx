import { ListSkeleton } from '@/ui/Loading'
import { PageSkeleton } from '@/PageSkeleton'
import { ConnectionSkeleton, connectionLayout } from './ConnectionSkeleton'
import { useState } from 'react'
import { useMutation } from '@tanstack/react-query'
import { ArrowLeft, ArrowUpRight, Check, ChevronRight, Plus, Radio, Trash2 } from 'lucide-react'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs'
import { Dialog } from '@/ui/Dialog'
import {
  Detail,
  Directory,
  DirectoryBack,
  DirectoryHeader,
  DirectoryList,
  DirectoryItem,
  SplitView,
} from '@/ui/Directory'
import { Notice } from '@/ui/Notice'
import { SearchInput } from '@/ui/SearchInput'
import { dateTime, label, request, useWorkflows, WorkflowOrigin, type Workspace } from '../api'
import { go, href } from '../navigation'
import { titleOf } from '../workflows/workflow'
import { AssignedBots } from './Assignments'
import { ConnectionForm } from './ConnectionForm'
import { ConnectionIcon } from './ConnectionIcon'
import { SlackGrant, SlackPanel } from './Slack'
import {
  connectionPath,
  refresh,
  slackTeams,
  useConnections,
  useProviders,
  useResource,
  type Detail as ConnectionDetail,
  type Connection,
  type Provider,
  type SlackTeam,
} from './api'

type PageProps = { workspace: Workspace; plugin?: string; name?: string }
const Uses = ({ connection, workspace }: { connection: Connection; workspace: Workspace }) => {
  const flows = useWorkflows(true)
  const ids = new Set(
    workspace.bots.filter((bot) => connection.bots.includes(bot.name)).map((bot) => bot.id),
  )
  const slack = connection.plugin === 'slack'
  const matches = flows.data?.filter((flow) => {
    if (!slack && !ids.has(flow.bot_id)) {
      return false
    }
    const trigger = flow.subscription.event_type.startsWith(connection.plugin + '.')
    const match =
      !slack ||
      flow.subscription.filter.conditions.some(
        (condition) =>
          condition.field === 'team_id' &&
          condition.operator === 'equals' &&
          condition.value === connection.name,
      )
    return (
      (trigger && match) ||
      flow.layout?.graph?.steps.some(
        (step) =>
          step.kind === 'output' &&
          step.delivery === 'plugin' &&
          step.plugin === connection.plugin &&
          (!slack ||
            step.target?.replace(/^https:\/\/app\.slack\.com\/client\//, '').split('/')[0] ===
              connection.name),
      )
    )
  })
  return (
    <section className="grid gap-3">
      <h3 className="font-semibold">Workflow triggers and outputs</h3>
      <p className="text-xs text-muted-foreground">
        {slack
          ? 'Only workflows that name this workspace are shown.'
          : 'Agents can also use this connection while running other tasks.'}
      </p>
      {!matches ? (
        flows.error ? (
          <Notice error={flows.error} retry={() => void flows.refetch()} />
        ) : (
          <ListSkeleton label="workflows" count={1} />
        )
      ) : matches.length ? (
        matches.map((flow) => (
          <a
            key={flow.subscription.id}
            className="flex items-center gap-3 rounded-lg border p-3 text-sm hover:bg-muted"
            href={href('workflows', flow.subscription.id)}
          >
            <span className="truncate">
              {workspace.bots.find((bot) => bot.id === flow.bot_id)?.display_name} · {titleOf(flow)}
            </span>
            {flow.subscription.origin === WorkflowOrigin.System && (
              <Badge variant="secondary">System · Read only</Badge>
            )}
            {flow.draft && <Badge variant="secondary">Draft</Badge>}
            <ArrowUpRight className="ml-auto size-4" />
          </a>
        ))
      ) : (
        <p className="text-sm text-muted-foreground">No matching workflows.</p>
      )}
    </section>
  )
}
const Settings = ({
  workspace,
  provider,
  name,
}: {
  workspace: Workspace
  provider: Provider
  name: string
}) => {
  const path = connectionPath({ plugin: provider.plugin, name })
  const query = useResource<ConnectionDetail>(path)
  const [removing, setRemoving] = useState(false)
  const [tab, setTab] = useState('access')
  const remove = useMutation({
    mutationFn: () => request(path, 'DELETE'),
    onSuccess: async () => {
      go('connections')
      await refresh()
    },
  })
  const check = useMutation({ mutationFn: () => request(path + '/check', 'POST') })
  const connection = query.data
  if (!connection) {
    return query.error ? (
      <Notice error={query.error} retry={() => void query.refetch()} />
    ) : (
      <ConnectionSkeleton />
    )
  }
  return (
    <div className="grid gap-6">
      <div className="flex flex-wrap items-center gap-4">
        <ConnectionIcon plugin={provider.plugin} />
        <div className="min-w-0 flex-1">
          <h2 className="truncate">{name}</h2>
          <p className="text-sm text-muted-foreground">
            {label(provider.plugin)} · Updated {dateTime(connection.updated_at)}
          </p>
        </div>
        {provider.checkable && (
          <Button variant="outline" size="sm" disabled={check.isPending} onClick={() => check.mutate()}>
            {check.isSuccess ? <Check className="text-success" /> : <Radio />}
            {check.isPending ? 'Checking…' : check.isSuccess ? 'Check again' : 'Test connection'}
          </Button>
        )}
      </div>
      {check.error && <Notice error={check.error} />}
      {check.isSuccess && (
        <p role="status" className="text-sm text-success">
          Access verified at {dateTime(new Date(check.submittedAt).toISOString())}.
        </p>
      )}
      <Tabs value={tab} onValueChange={setTab} className="gap-6">
        <TabsList variant="line" aria-label="Connection settings">
          <TabsTrigger value="access">Bot access</TabsTrigger>
          <TabsTrigger value="settings">Settings</TabsTrigger>
        </TabsList>
        <TabsContent value="access" className="grid gap-7 data-[state=inactive]:hidden">
          <AssignedBots workspace={workspace} connection={connection} />
          <Uses workspace={workspace} connection={connection} />
        </TabsContent>
        <TabsContent value="settings" className="grid gap-8 data-[state=inactive]:hidden">
          <ConnectionForm
            workspace={workspace}
            provider={provider}
            existing={connection}
            onSaved={() => {
              check.reset()
            }}
          />
          <section className="flex flex-wrap items-center justify-between gap-3 border-t pt-5">
            <p className="text-sm text-muted-foreground">
              {connection.bots.length
                ? 'Disconnect all bots before deleting.'
                : 'Delete this connection and its credentials.'}
            </p>
            <Button
              variant="outline"
              className="text-destructive"
              disabled={!!connection.bots.length}
              onClick={() => setRemoving(true)}
            >
              <Trash2 />
              Delete connection
            </Button>
          </section>
        </TabsContent>
      </Tabs>
      {removing && (
        <Dialog title="Delete connection?" onClose={() => setRemoving(false)}>
          <p className="mb-5 text-sm">
            This permanently removes {name} from Tanuki. You will need new credentials to reconnect it.
          </p>
          {remove.error && <Notice error={remove.error} />}
          <div className="flex justify-end gap-2">
            <Button variant="ghost" onClick={() => setRemoving(false)}>
              Cancel
            </Button>
            <Button variant="destructive" onClick={() => remove.mutate()} disabled={remove.isPending}>
              Delete
            </Button>
          </div>
        </Dialog>
      )}
    </div>
  )
}
export const Connections = ({ workspace, plugin, name }: PageProps) => {
  const [search, setSearch] = useState('')
  const providers = useProviders()
  const list = useConnections()
  const slack = workspace.plugins.includes('slack')
  const teams = useResource<SlackTeam[]>(slackTeams, slack)
  const error = providers.error ?? list.error ?? teams.error
  if (!providers.data || !list.data || (slack && !teams.data)) {
    return error ? (
      <Notice error={error} retry={() => void refresh()} />
    ) : (
      <PageSkeleton page="connections" item={plugin} />
    )
  }
  const rows = [
    ...list.data.map((item) => ({
      ...item,
      subtitle:
        label(item.plugin) + ' · ' + item.bots.length + (item.bots.length === 1 ? ' bot' : ' bots'),
    })),
    ...(teams.data ?? []).map((team) => ({
      plugin: 'slack',
      name: team.team_id,
      subtitle: 'Slack workspace',
    })),
  ]
  const visible = rows.filter((row) =>
    (row.name + ' ' + row.subtitle).toLowerCase().includes(search.trim().toLowerCase()),
  )
  const current = plugin ? rows.find((row) => row.plugin === plugin && row.name === name) : rows[0]
  const adding = plugin === 'new' || (!plugin && !rows.length)
  const provider = providers.data.find((item) => item.plugin === (adding ? name : current?.plugin))
  const choices = [
    ...providers.data.map((item) => ({ plugin: item.plugin, description: item.description })),
    ...(slack
      ? [
          {
            plugin: 'slack',
            description: 'Create a Slack app for each bot and install it in your workspace.',
          },
        ]
      : []),
  ].sort((a, b) => label(a.plugin).localeCompare(label(b.plugin)))
  return (
    <SplitView showDetail={!!plugin || !rows.length}>
      <Directory aria-label="Connection directory">
        <DirectoryHeader>
          <div className="flex items-center justify-between gap-3">
            <h1>Connections</h1>
            <Button size="icon-sm" asChild>
              <a href={href('connections', 'new')} aria-label="Add connection">
                <Plus />
              </a>
            </Button>
          </div>
          <SearchInput
            placeholder="Search connections…"
            aria-label="Search connections"
            value={search}
            onChange={(e) => setSearch(e.target.value)}
          />
        </DirectoryHeader>
        <DirectoryList>
          {visible.map((row) => (
            <DirectoryItem
              key={row.plugin + '/' + row.name}
              aria-current={current === row ? 'page' : undefined}
              href={href('connections', row.plugin, row.name)}
            >
              <ConnectionIcon plugin={row.plugin} />
              <div className="min-w-0">
                <strong>{row.name}</strong>
                <small>{row.subtitle}</small>
              </div>
            </DirectoryItem>
          ))}
          {!visible.length && (
            <Notice>{rows.length ? 'No matches.' : 'No saved connections yet.'}</Notice>
          )}
        </DirectoryList>
      </Directory>
      <Detail
        key={[plugin, name, current?.name].join('/')}
        className="[scrollbar-gutter:stable]"
        aria-label="Connection details"
      >
        <div className={connectionLayout}>
          {(rows.length > 0 || name) && (
            <DirectoryBack
              className={adding && name ? 'mb-0 min-[900px]:inline-flex' : undefined}
              href={href('connections', ...(adding && name ? ['new'] : []))}
            >
              <ArrowLeft className="size-4" />
              {adding && name ? 'Choose integration' : 'All connections'}
            </DirectoryBack>
          )}
          {error && <Notice error={error} />}
          {adding ? (
            name ? (
              <>
                <div className="flex gap-3 items-center">
                  <ConnectionIcon plugin={name} />
                  <h2>Connect {label(name)}</h2>
                </div>
                {name === 'slack' && slack ? (
                  <SlackGrant onSaved={(id) => go('connections', 'slack', id)} />
                ) : provider ? (
                  <ConnectionForm
                    workspace={workspace}
                    provider={provider}
                    onSaved={(next) => go('connections', next.plugin, next.name)}
                  />
                ) : (
                  <Notice>Integration unavailable.</Notice>
                )}
              </>
            ) : (
              <>
                <header className="grid gap-2">
                  <h2>Add a connection</h2>
                  <p className="text-sm text-muted-foreground">
                    Choose a service, then decide which bots can use it.
                  </p>
                </header>
                <div className="grid gap-3">
                  {choices.map((item) => (
                    <a
                      key={item.plugin}
                      href={href('connections', 'new', item.plugin)}
                      className="flex items-start gap-4 rounded-xl border bg-card p-4 transition-colors hover:border-primary/50 hover:bg-muted/50"
                    >
                      <ConnectionIcon plugin={item.plugin} />
                      <div className="min-w-0 flex-1">
                        <strong>{label(item.plugin)}</strong>
                        <p className="mt-1 text-sm leading-relaxed text-muted-foreground">
                          {item.description}
                        </p>
                      </div>
                      <ChevronRight className="mt-2 size-4 shrink-0 text-muted-foreground" />
                    </a>
                  ))}
                </div>
              </>
            )
          ) : current?.plugin === 'slack' ? (
            <>
              <SlackPanel team={current.name} workspace={workspace} />
              <Uses
                workspace={workspace}
                connection={{ plugin: 'slack', name: current.name, bots: [] }}
              />
            </>
          ) : current && provider ? (
            <Settings provider={provider} name={current.name} workspace={workspace} />
          ) : (
            <Notice>Connection unavailable.</Notice>
          )}
        </div>
      </Detail>
    </SplitView>
  )
}
