import { useEffect, useRef } from 'react'
import { useQuery } from '@tanstack/react-query'
import { Plus, Server } from 'lucide-react'
import { Button } from '@/components/ui/button'
import type { PageProps } from '@/extensions/types'
import { client } from '../api'
import { go, href } from '../navigation'
import { Dialog } from '../ui/Dialog'
import { Notice } from '../ui/Notice'
import { EmptyState, SettingsCard, SettingsRow, SettingsSection } from '../ui/Settings'
import { settingsLayout } from '../ui/settingsLayout'
import { LimitsForm } from './LimitsForm'
import { Locked } from './Locked'
import { McpServerForm } from './McpServerForm'
import { Plugins } from './Plugins'
import { RestartBar } from './RestartBar'
import { settingsQuery } from './settings'
import { SettingsSkeleton } from './SettingsSkeleton'

const toolCount = (count: number) => count + (count === 1 ? ' tool' : ' tools')

export const General = ({ item, action }: PageProps) => {
  const settings = useQuery({
    ...settingsQuery,
    refetchInterval: (query) => (query.state.data?.restart === 'restarting' ? 2000 : false),
  })
  const restart = settings.data?.restart
  const previous = useRef(restart)
  useEffect(() => {
    if (previous.current === 'restarting' && restart !== 'restarting') {
      void client.invalidateQueries()
    }
    previous.current = restart
  }, [restart])
  if (!settings.data) {
    return settings.error ? (
      <Notice error={settings.error} retry={() => void settings.refetch()} />
    ) : (
      <SettingsSkeleton />
    )
  }
  const { limits, plugins, mcp_servers: servers, problems } = settings.data
  const adding = action === 'create'
  const current = adding ? undefined : servers.find((server) => server.name === item && !server.locked)
  const close = () => go('settings')
  return (
    <div className={settingsLayout}>
      <RestartBar state={settings.data.restart} problems={problems} />
      <LimitsForm limits={limits} />
      <SettingsSection
        title="MCP servers"
        action={
          <Button size="sm" variant="outline" asChild>
            <a href={href('settings', 'new', 'create')}>
              <Plus />
              Add server
            </a>
          </Button>
        }
      >
        {servers.length ? (
          <SettingsCard>
            {servers.map((server) => (
              <SettingsRow
                key={server.name}
                icon={<Server aria-hidden className="size-4 shrink-0 text-muted-foreground" />}
                title={server.name}
                description={server.url + ' · ' + toolCount(server.tools.length)}
              >
                {server.locked ? (
                  <Locked />
                ) : (
                  <Button size="sm" variant="outline" asChild>
                    <a href={href('settings', server.name)} aria-label={'Edit ' + server.name}>
                      Edit
                    </a>
                  </Button>
                )}
              </SettingsRow>
            ))}
          </SettingsCard>
        ) : (
          <EmptyState icon={<Server />} title="No MCP servers yet" />
        )}
      </SettingsSection>
      <Plugins plugins={plugins} />
      {(adding || current) && (
        <Dialog title={current ? 'Edit ' + current.name : 'Add MCP server'} onClose={close}>
          <McpServerForm key={current?.name} server={current} onDone={close} />
        </Dialog>
      )}
    </div>
  )
}
