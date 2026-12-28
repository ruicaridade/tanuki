import { ListSkeleton } from '@/ui/Loading'
import { useState } from 'react'
import { Button } from '@/components/ui/button'
import { Badge } from '@/components/ui/badge'
import { Notice } from '@/ui/Notice'
import { label, type Workspace, type Bot } from '../api'
import { href } from '../navigation'
import { ConnectBot } from './Assignments'
import { extensionsFor } from '@/extensions/registry'
import { ConnectionIcon } from './ConnectionIcon'
import { useConnections, useProviders } from './api'

type Props = { bot: Bot; workspace: Workspace }
export const BotConnections = ({ bot, workspace }: Props) => {
  if (!workspace.user.admin) {
    return (
      <section className="grid gap-4">
        <h2 className="text-base">Connections</h2>
        {bot.connections.map((plugin) => (
          <div key={plugin} className="flex items-center gap-3">
            <ConnectionIcon plugin={plugin} />
            {label(plugin)}
            <Badge variant="secondary">Assigned</Badge>
          </div>
        ))}
        <p className="text-sm text-muted-foreground">
          {bot.connections.length ? '' : 'No named connections assigned. '}Ask an administrator to change
          access or manage apps.
        </p>
      </section>
    )
  }
  return <ManageBot bot={bot} workspace={workspace} />
}

const ManageBot = ({ bot, workspace }: Props) => {
  const providers = useProviders()
  const connections = useConnections()
  const [open, setOpen] = useState('')
  if (!providers.data || !connections.data) {
    const error = providers.error ?? connections.error
    return error ? <Notice error={error} /> : <ListSkeleton label="bot connections" />
  }
  const rows = providers.data
    .map(({ plugin }) => ({
      plugin,
      assigned: connections.data.find((item) => item.plugin === plugin && item.bots.includes(bot.name)),
    }))
    .sort(
      (a, b) =>
        Number(!!b.assigned) - Number(!!a.assigned) || label(a.plugin).localeCompare(label(b.plugin)),
    )
  return (
    <div className="grid gap-5">
      <div className="flex items-center gap-3 justify-between flex-wrap">
        <h2 className="text-base">Connections</h2>
        <Button variant="outline" size="sm" asChild>
          <a href={href('connections')}>Manage workspace</a>
        </Button>
      </div>
      <div className="divide-y rounded-xl border bg-card">
        {rows.map(({ plugin, assigned }) => (
          <div key={plugin} className="flex min-h-15 items-center gap-3.5 px-4 py-2.5">
            <ConnectionIcon plugin={plugin} />
            <div className="grid min-w-0 flex-1">
              <strong className="font-medium">{label(plugin)}</strong>
              {assigned ? (
                <a
                  className="truncate text-xs text-muted-foreground hover:underline"
                  href={href('connections', plugin, assigned.name)}
                >
                  {assigned.name}
                </a>
              ) : (
                <small>Not connected</small>
              )}
            </div>
            <Button variant="outline" size="sm" onClick={() => setOpen(plugin)}>
              {assigned ? 'Manage' : 'Connect'}
            </Button>
          </div>
        ))}
      </div>
      {open && <ConnectBot bot={bot} workspace={workspace} plugin={open} onClose={() => setOpen('')} />}
      {extensionsFor(workspace).map(({ name, extension }) => {
        const Setup = extension.connection?.setup
        return Setup && <Setup key={name} bot={bot} />
      })}
    </div>
  )
}
