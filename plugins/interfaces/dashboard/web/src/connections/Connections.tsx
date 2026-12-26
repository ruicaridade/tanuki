import { ExtensionSlot } from '@/extensions/ExtensionSlot'
import { ListSkeleton } from '@/ui/Loading'
import { ConnectionPageSkeleton, ConnectionSkeleton, connectionLayout } from './ConnectionSkeleton'
import { useState } from 'react'
import { useMutation, useQueries } from '@tanstack/react-query'
import { Cable, Check, ChevronRight, Plus, Radio, Trash2 } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs'
import { Dialog } from '@/ui/Dialog'
import { Notice } from '@/ui/Notice'
import { PageActions, PageCrumb, PageToolbar } from '@/ui/PageHeader'
import { Row, RowGroup, RowMeta } from '@/ui/Rows'
import { SettingsCard, SettingsRow, SettingsSection } from '@/ui/Settings'
import { SearchInput } from '@/ui/SearchInput'
import { dateTime, label, request, type Workspace } from '../api'
import { go, href } from '../navigation'
import { extensionsFor } from '@/extensions/registry'
import type { ConnectionProps } from '@/extensions/types'
import { AssignedBots } from './Assignments'
import { ConnectionForm } from './ConnectionForm'
import { ConnectionIcon } from './ConnectionIcon'

import {
  connectionPath,
  refresh,
  managementKey,
  useConnections,
  useProviders,
  useResource,
  type Detail as ConnectionDetail,
  type Provider,
} from './api'

type PageProps = { workspace: Workspace; plugin?: string; name?: string }
const Panels = (context: ConnectionProps) => (
  <ExtensionSlot
    name="connections.panels"
    context={context}
    loading={<ListSkeleton count={1} label="connection details" />}
  />
)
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
          <h2 className="truncate text-xl">{name}</h2>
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
          <Panels workspace={workspace} connection={connection} />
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
          <section className="flex flex-wrap items-center justify-between gap-3 rounded-xl border bg-card p-4">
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
  const custom = extensionsFor(workspace).flatMap(({ name, extension }) =>
    extension.connection ? [{ plugin: name, ...extension.connection }] : [],
  )
  const resources = useQueries({
    queries: custom.map(({ plugin, list }) => ({ queryKey: [...managementKey, plugin], queryFn: list })),
  })
  const error = providers.error ?? list.error ?? resources.find((resource) => resource.error)?.error
  if (
    !providers.data ||
    !list.data ||
    (!list.data.length && resources.some((resource) => resource.isPending))
  ) {
    return error ? (
      <Notice error={error} retry={() => void refresh()} />
    ) : (
      <ConnectionPageSkeleton item={plugin} />
    )
  }
  const rows = [
    ...list.data.map((item) => ({
      ...item,
      subtitle:
        label(item.plugin) + ' · ' + item.bots.length + (item.bots.length === 1 ? ' bot' : ' bots'),
    })),
    ...resources.flatMap(
      (resource, index) =>
        resource.data?.map((row) => ({ ...row, plugin: custom[index]!.plugin })) ?? [],
    ),
  ]
  const visible = rows.filter((row) =>
    (row.name + ' ' + row.subtitle).toLowerCase().includes(search.trim().toLowerCase()),
  )
  const adding = plugin === 'new'
  const current = plugin ? rows.find((row) => row.plugin === plugin && row.name === name) : undefined
  const target = adding ? name : current?.plugin
  const provider = providers.data.find((item) => item.plugin === target)
  const source = custom.find((entry) => entry.plugin === target)
  const Create = source?.create
  const DetailPanel = source?.detail
  const choices = [
    ...providers.data.map((item) => ({ plugin: item.plugin, description: item.description })),
    ...custom,
  ].sort((a, b) => label(a.plugin).localeCompare(label(b.plugin)))
  if (!plugin) {
    return (
      <>
        <PageActions>
          <Button size="sm" asChild>
            <a href={href('connections', 'new')}>
              <Plus />
              Add connection
            </a>
          </Button>
        </PageActions>
        <PageToolbar>
          <SearchInput
            className="max-w-64"
            placeholder="Search connections…"
            aria-label="Search connections"
            value={search}
            onChange={(event) => setSearch(event.target.value)}
          />
        </PageToolbar>
        {error && <Notice error={error} retry={() => void refresh()} />}
        {visible.length > 0 && (
          <RowGroup title="Connected" count={visible.length}>
            {visible.map((row) => (
              <Row key={row.plugin + '/' + row.name} href={href('connections', row.plugin, row.name)}>
                <ConnectionIcon plugin={row.plugin} small />
                <span className="min-w-0 truncate font-medium">{row.name}</span>
                <RowMeta className="ml-auto">{row.subtitle}</RowMeta>
              </Row>
            ))}
          </RowGroup>
        )}
        {!visible.length && (
          <Notice>
            <Cable aria-hidden className="size-7 stroke-[1.5]" />
            {rows.length ? 'No matches.' : 'Connect a service, then decide which bots can use it.'}
          </Notice>
        )}
      </>
    )
  }
  return (
    <>
      <PageCrumb>
        {adding && name ? (
          <>
            <a className="text-muted-foreground hover:text-foreground" href={href('connections', 'new')}>
              Add
            </a>
            <ChevronRight aria-hidden className="size-3.5 text-muted-foreground/60" />
            {label(name)}
          </>
        ) : (
          <span className="truncate">{adding ? 'Add connection' : name}</span>
        )}
      </PageCrumb>
      <div key={[plugin, name].join('/')} className={connectionLayout}>
        {error && <Notice error={error} />}
        {adding ? (
          name ? (
            <>
              <div className="flex items-center gap-3">
                <ConnectionIcon plugin={name} />
                <h2 className="text-xl">Connect {label(name)}</h2>
              </div>
              {Create ? (
                <Create onSaved={(id) => go('connections', name, id)} />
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
            <SettingsSection
              title="Add a connection"
              description="Choose a service, then decide which bots can use it."
            >
              <SettingsCard className="overflow-hidden">
                {choices.map((item) => (
                  <a
                    key={item.plugin}
                    href={href('connections', 'new', item.plugin)}
                    className="transition-colors duration-75 hover:bg-muted/60 focus-visible:-outline-offset-2"
                  >
                    <SettingsRow
                      icon={<ConnectionIcon plugin={item.plugin} />}
                      title={label(item.plugin)}
                      description={item.description}
                    >
                      <ChevronRight aria-hidden className="size-4 text-muted-foreground" />
                    </SettingsRow>
                  </a>
                ))}
              </SettingsCard>
            </SettingsSection>
          )
        ) : current && DetailPanel ? (
          <>
            <DetailPanel name={current.name} workspace={workspace} />
            <Panels
              workspace={workspace}
              connection={{ plugin: current.plugin, name: current.name, bots: [] }}
            />
          </>
        ) : current && provider ? (
          <Settings provider={provider} name={current.name} workspace={workspace} />
        ) : (
          <Notice>Connection unavailable.</Notice>
        )}
      </div>
    </>
  )
}
