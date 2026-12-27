import { ConnectionPageSkeleton, ConnectionSkeleton, connectionLayout } from './ConnectionSkeleton'
import { Suspense, useState } from 'react'
import { useQueries } from '@tanstack/react-query'
import { Cable, ChevronRight, Plus } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Notice } from '@/ui/Notice'
import { PageActions, PageCrumb, PageToolbar } from '@/ui/PageHeader'
import { Row, RowGroup, RowMeta } from '@/ui/Rows'
import { SettingsCard, SettingsRow, SettingsSection } from '@/ui/Settings'
import { SearchInput } from '@/ui/SearchInput'
import { label, type Workspace } from '../api'
import { go, href } from '../navigation'
import { extensionsFor } from '@/extensions/registry'
import { ConnectionPanels } from './ConnectionPanels'
import { connectionForm, connectionSettings } from './panels'
import { ConnectionIcon } from './ConnectionIcon'

import { refresh, managementKey, useConnections, useProviders } from './api'

type PageProps = { workspace: Workspace; plugin?: string; name?: string }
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
        <Suspense fallback={<ConnectionSkeleton />}>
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
                  <connectionForm.component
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
              <ConnectionPanels
                workspace={workspace}
                connection={{ plugin: current.plugin, name: current.name, bots: [] }}
              />
            </>
          ) : current && provider ? (
            <connectionSettings.component
              provider={provider}
              name={current.name}
              workspace={workspace}
            />
          ) : (
            <Notice>Connection unavailable.</Notice>
          )}
        </Suspense>
      </div>
    </>
  )
}
