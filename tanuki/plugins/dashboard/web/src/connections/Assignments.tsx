import { CardSkeleton } from '@/ui/Loading'
import { useState } from 'react'
import { useMutation } from '@tanstack/react-query'
import { Plus, Settings2, Unplug } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Label } from '@/components/ui/label'
import { SelectItem } from '@/components/ui/select'
import { Dialog } from '@/ui/Dialog'
import { SelectField } from '@/ui/SelectField'
import { Notice } from '@/ui/Notice'
import { Portrait } from '@/ui/Portrait'
import { label, request, type Workspace, type Bot } from '../api'
import { ConnectionForm } from './ConnectionForm'
import { collect, Fields } from './Fields'
import {
  assignments,
  connectionPath,
  refresh,
  useConnections,
  useProviders,
  useResource,
  type Assignment,
  type Detail,
  type Provider,
  type Values,
} from './api'

type LinkProps = { bot: Bot; workspace: Workspace; plugin: string; name?: string; onClose: () => void }
const Options = ({
  workspace,
  bot,
  plugin,
  provider,
  name,
  previous,
  onClose,
}: LinkProps & { name: string; provider: Provider; previous?: Assignment }) => {
  const [settings, setSettings] = useState<Values>(
    previous?.connection === name ? previous.settings : {},
  )
  const [disconnect, setDisconnect] = useState(false)
  const current = previous?.connection === name
  const save = useMutation({
    mutationFn: async () => {
      const url = assignments(bot) + '/' + encodeURIComponent(plugin)
      if (disconnect) {
        return request(url, 'DELETE')
      }
      return request(url, 'PUT', {
        connection: name,
        settings: collect(provider.bot_settings_schema, settings),
      })
    },
    onSuccess: async () => {
      await refresh()
      onClose()
    },
  })
  return (
    <form
      className="grid gap-4"
      onSubmit={(event) => {
        event.preventDefault()
        save.mutate()
      }}
    >
      {disconnect ? (
        <p className="text-sm">
          Disconnect {bot.display_name} from {name}? Workflows using this connection may stop working.
        </p>
      ) : (
        <>
          {previous && !current && (
            <p className="rounded-lg bg-muted p-3 text-sm">
              This replaces {bot.display_name}’s connection to <strong>{previous.connection}</strong>.
              Existing workflows will use {name}.
            </p>
          )}
          <Fields
            schema={provider.bot_settings_schema}
            value={settings}
            onChange={setSettings}
            bots={workspace.bots}
          />
          {plugin === 'google_drive' &&
            settings.all_drives !== true &&
            !String(settings.drives ?? '').trim() && (
              <p className="text-sm text-muted-foreground">
                Choose at least one shared drive or explicitly allow all drives to give this bot access.
              </p>
            )}
        </>
      )}
      {save.error && <Notice error={save.error} />}
      <div className="flex items-center gap-2 justify-end flex-wrap">
        {current && (
          <Button
            variant="ghost"
            type="button"
            disabled={save.isPending}
            onClick={() => setDisconnect(!disconnect)}
          >
            {disconnect ? (
              'Cancel'
            ) : (
              <>
                <Unplug /> Disconnect
              </>
            )}
          </Button>
        )}
        <Button variant={disconnect ? 'destructive' : 'default'} disabled={save.isPending} type="submit">
          {disconnect
            ? 'Confirm disconnect'
            : current
              ? 'Save access'
              : previous
                ? 'Replace connection'
                : 'Connect bot'}
        </Button>
      </div>
    </form>
  )
}
const SelectConnection = (props: LinkProps) => {
  const { bot, plugin, name, workspace, onClose } = props
  const providers = useProviders()
  const list = useConnections()
  const assigned = useResource<Assignment[]>(assignments(bot))
  const [chosen, setChosen] = useState(name)
  const [create, setCreate] = useState(false)
  const previous = assigned.data?.find((item) => item.plugin === plugin)
  const options = list.data?.filter((item) => item.plugin === plugin) ?? []
  const provider = providers.data?.find((item) => item.plugin === plugin)
  const active = chosen ?? previous?.connection ?? options[0]?.name
  const error = providers.error ?? list.error ?? assigned.error
  if (error || !providers.data || !list.data || !assigned.data) {
    return error ? <Notice error={error} /> : <CardSkeleton label="connections" count={1} />
  }
  if (!provider) {
    return <Notice>This integration is unavailable.</Notice>
  }
  return (
    <div className="grid gap-5">
      <div className="flex items-center gap-3">
        <Portrait bot={bot} size={32} />
        <strong>{bot.display_name}</strong>
      </div>
      {create || !options.length ? (
        <>
          <p className="text-sm text-muted-foreground">
            Create a workspace connection first. Then choose what this bot can access.
          </p>
          <ConnectionForm
            workspace={workspace}
            provider={provider}
            botId={bot.id}
            onSaved={(next) => {
              setChosen(next.name)
              setCreate(false)
            }}
          />
          {options.length > 0 && (
            <Button variant="ghost" onClick={() => setCreate(false)}>
              Use existing connection
            </Button>
          )}
        </>
      ) : (
        <>
          {name ? (
            <p className="text-sm">
              Connection · <strong>{name}</strong>
            </p>
          ) : (
            <div className="grid gap-2">
              <Label>
                Connection
                <SelectField value={active} onValueChange={setChosen}>
                  {options.map((item) => (
                    <SelectItem key={item.name} value={item.name}>
                      {item.name}
                    </SelectItem>
                  ))}
                </SelectField>
              </Label>
              <Button variant="outline" size="sm" onClick={() => setCreate(true)}>
                <Plus />
                New connection
              </Button>
            </div>
          )}
          {active && (
            <BoundOptions
              {...props}
              key={active}
              name={active}
              previous={previous}
              provider={provider}
              onClose={onClose}
            />
          )}
        </>
      )}
    </div>
  )
}
const BoundOptions = (
  props: LinkProps & { name: string; provider: Provider; previous?: Assignment },
) => {
  const detail = useResource<Detail>(connectionPath(props))
  const [editing, setEditing] = useState(false)
  if (!detail.data) {
    return detail.error ? (
      <Notice error={detail.error} />
    ) : (
      <CardSkeleton label="connection settings" count={1} />
    )
  }
  const bound = detail.data.settings.bot_id
  if (bound && bound !== props.bot.id && props.previous?.connection !== props.name) {
    return <Notice>This connection belongs to another bot.</Notice>
  }
  if (editing) {
    return (
      <>
        <ConnectionForm
          workspace={props.workspace}
          provider={props.provider}
          existing={detail.data}
          onSaved={() => setEditing(false)}
        />
        <Button type="button" variant="ghost" onClick={() => setEditing(false)}>
          Back to bot access
        </Button>
      </>
    )
  }
  return (
    <>
      {props.plugin === 'google_drive' && (
        <div className="grid gap-2 rounded-lg border p-3 text-sm">
          <span>
            {detail.data.settings.read_only ? 'Read only' : 'Read and write'} ·{' '}
            {detail.data.settings.notifications ? 'Google Workspace push' : 'Checks every minute'}
          </span>
          {!detail.data.settings.notifications && (
            <p className="text-muted-foreground">
              File triggers work automatically. Comments, replies, approvals and permissions need Google
              Workspace push.
            </p>
          )}
          <Button type="button" variant="outline" size="sm" onClick={() => setEditing(true)}>
            Connection settings
          </Button>
        </div>
      )}
      <Options {...props} />
    </>
  )
}
export const ConnectBot = (props: LinkProps) => (
  <Dialog title={label(props.plugin) + ' access'} onClose={props.onClose}>
    <SelectConnection {...props} />
  </Dialog>
)

export const AssignedBots = ({
  workspace,
  connection,
}: {
  workspace: Workspace
  connection: Detail
}) => {
  const [editing, setEditing] = useState<Bot>()
  const assignable = workspace.bots.filter(
    (bot) =>
      !connection.bots.includes(bot.name) &&
      (!connection.settings.bot_id || connection.settings.bot_id === bot.id),
  )
  return (
    <section className="grid gap-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <h3 className="font-semibold">Assigned bots · {connection.bots.length}</h3>
        {assignable.length > 0 && (
          <SelectField
            aria-label="Assign a bot"
            value=""
            placeholder="Assign bot"
            className="w-40"
            onValueChange={(id) => setEditing(assignable.find((bot) => bot.id === id))}
          >
            {assignable.map((bot) => (
              <SelectItem key={bot.id} value={bot.id}>
                {bot.display_name}
              </SelectItem>
            ))}
          </SelectField>
        )}
      </div>
      {!connection.bots.length && (
        <p className="text-sm text-muted-foreground">
          No bot has access yet. Assign a bot to choose its permissions.
        </p>
      )}
      {connection.bots.map((name) => {
        const bot = workspace.bots.find((b) => b.name === name)
        return (
          <div key={name} className="flex items-center gap-3">
            {bot && <Portrait bot={bot} size={36} />}
            <span className="min-w-0 truncate">{bot?.display_name ?? name}</span>
            {bot && (
              <Button size="sm" variant="outline" className="ml-auto" onClick={() => setEditing(bot)}>
                <Settings2 /> Access
              </Button>
            )}
          </div>
        )
      })}
      {editing && (
        <ConnectBot
          workspace={workspace}
          bot={editing}
          plugin={connection.plugin}
          name={connection.name}
          onClose={() => setEditing(undefined)}
        />
      )}
    </section>
  )
}
