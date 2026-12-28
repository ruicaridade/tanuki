import { ListSkeleton } from '@/ui/Loading'
import { useEffect, useState } from 'react'
import { useMutation, useQuery } from '@tanstack/react-query'
import { ExternalLink, MessageSquare, RefreshCw } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { Badge } from '@/components/ui/badge'
import { Notice } from '@/ui/Notice'
import { Portrait } from '@/ui/Portrait'
import { Dialog } from '@/ui/Dialog'
import { go } from '@/navigation'
import { label, request, type Bot, type Workspace } from '@/api'
import {
  managementKey,
  refresh,
  slackApps,
  slackAppSettings,
  slackTeam,
  slackTeams,
  useResource,
  type SlackApp,
  type SlackTeam,
  type UndeletedApp,
} from './api'

const awaitingDeletion = 'awaiting_deletion'
const pollInterval = 4000

const tokens = {
  bot: {
    field: 'bot_token',
    path: '/bot-token',
    page: '/oauth',
    link: 'Install in Slack',
    label: 'Bot User OAuth Token',
    prefix: 'xoxb-',
    hint: 'OAuth & Permissions → Install to Workspace, then copy the token.',
  },
  app: {
    field: 'app_token',
    path: '/app-token',
    page: '/general',
    link: 'Open in Slack',
    label: 'App-level token',
    prefix: 'xapp-',
    hint: 'Basic Information → App-Level Tokens → Generate, with the connections:write scope.',
  },
}
type TokenKind = keyof typeof tokens

const isUsable = (app: SlackApp) => ['installed', 'outdated'].includes(app.status)
const isSettled = (app: SlackApp) =>
  isUsable(app)
    ? app.needs_app_token || !!app.connected_at
    : !['pending', awaitingDeletion].includes(app.status)

const describe = (app: SlackApp) => {
  if (isUsable(app) && !app.connected_at) {
    if (app.needs_app_token) {
      return 'Needs app token'
    }
    return app.connection_error ? 'Not connected' : 'Connecting…'
  }
  return app.status === 'installed' ? 'Connected' : label(app.status)
}

const findMissingToken = (app: SlackApp): TokenKind | undefined => {
  if (app.needs_app_token) {
    return 'app'
  }
  return ['created', 'outdated'].includes(app.status) ? 'bot' : undefined
}

export const SlackGrant = ({ onSaved }: { onSaved: (team: string) => void }) => {
  const [error, setError] = useState<Error>()
  const [saving, setSaving] = useState(false)
  return (
    <form
      className="grid gap-4"
      onSubmit={async (event) => {
        event.preventDefault()
        const form = event.currentTarget
        const token = new FormData(form).get('refresh_token')
        setSaving(true)
        setError(undefined)
        try {
          const team = await request<{ team_id: string }>(slackTeams, 'PUT', {
            refresh_token: token,
          })
          form.reset()
          await refresh()
          onSaved(team.team_id)
        } catch (reason) {
          setError(reason instanceof Error ? reason : new Error('Could not connect Slack.'))
        } finally {
          setSaving(false)
        }
      }}
    >
      <Label>
        App configuration refresh token
        <Input
          required
          name="refresh_token"
          placeholder="xoxe-…"
          type="password"
          autoComplete="new-password"
          maxLength={2048}
        />
      </Label>
      <p className="text-sm text-muted-foreground">
        Use an app configuration token from the workspace you want to manage.
      </p>
      {error && <Notice error={error} />}
      <Button className="justify-self-start" disabled={saving}>
        Connect workspace
      </Button>
    </form>
  )
}

const TokenForm = ({ kind, app, path }: { kind: TokenKind; app: SlackApp; path: string }) => {
  const token = tokens[kind]
  const save = useMutation({
    mutationFn: (value: FormDataEntryValue | null) =>
      request(path + '/' + encodeURIComponent(app.team_id) + token.path, 'PUT', {
        [token.field]: value,
      }),
    onSuccess: refresh,
  })
  return (
    <form
      className="grid gap-2"
      onSubmit={(event) => {
        event.preventDefault()
        save.mutate(new FormData(event.currentTarget).get('token'))
      }}
    >
      <Label>
        {token.label}
        <Input
          required
          name="token"
          placeholder={token.prefix + '…'}
          pattern={token.prefix + '.+'}
          title={'A token that starts with ' + token.prefix}
          type="password"
          autoComplete="new-password"
          maxLength={2048}
        />
      </Label>
      <p className="text-sm text-muted-foreground">{token.hint}</p>
      {save.error && <Notice error={save.error} />}
      <div className="flex flex-wrap gap-2">
        <Button size="sm" disabled={save.isPending}>
          Save
        </Button>
        {app.app_id && (
          <Button asChild size="sm" variant="outline">
            <a target="_blank" rel="noreferrer" href={slackAppSettings(app.app_id) + token.page}>
              {token.link} <ExternalLink />
            </a>
          </Button>
        )}
      </div>
    </form>
  )
}

export const SlackBot = ({ bot, team, removing }: { bot: Bot; team: string; removing: boolean }) => {
  const path = slackApps(bot)
  const apps = useQuery({
    queryKey: [...managementKey, path],
    queryFn: () => request<SlackApp[]>(path),
    staleTime: 0,
    gcTime: 0,
    refetchInterval: (query) => (query.state.data?.every(isSettled) === false ? pollInterval : false),
  })
  const app = apps.data?.find((item) => item.team_id === team)
  const missing = app && !removing ? findMissingToken(app) : undefined
  const problem =
    app?.connection_error ?? (app?.status !== awaitingDeletion ? app?.failure_reason : undefined)
  const [replacing, setReplacing] = useState(false)
  const replaceable: TokenKind[] = replacing && problem ? ['app', 'bot'] : []
  const kinds = missing ? [missing] : replaceable
  const connect = useMutation({
    mutationFn: () => request<SlackApp>(path, 'POST', { team_id: team }),
    onSuccess: async () => {
      await apps.refetch()
    },
  })
  return (
    <div className="grid gap-2">
      <div className="flex items-center flex-wrap gap-3">
        <Portrait bot={bot} size={24} />
        <strong className="truncate font-medium">{bot.display_name}</strong>
        <div className="ml-auto flex items-center gap-2">
          {app && <Badge variant="secondary">{describe(app)}</Badge>}
          {apps.data && !removing && (!app || app.status === 'failed') && (
            <Button
              size="sm"
              variant="outline"
              disabled={connect.isPending}
              onClick={() => connect.mutate()}
            >
              {app ? 'Retry' : 'Create Slack app'}
            </Button>
          )}
          {app?.connection_error && !missing && !replacing && (
            <Button size="sm" variant="outline" onClick={() => setReplacing(true)}>
              Replace tokens
            </Button>
          )}
          <Button
            aria-label={'Refresh Slack status for ' + bot.display_name}
            variant="ghost"
            size="icon-sm"
            disabled={apps.isFetching}
            onClick={() => void apps.refetch()}
          >
            <RefreshCw className={apps.isFetching ? 'animate-spin' : ''} />
          </Button>
        </div>
      </div>
      {problem && <p className="text-sm text-destructive">{problem}</p>}
      {app && kinds.map((kind) => <TokenForm key={kind} kind={kind} app={app} path={path} />)}
      {(apps.error || connect.error) && <Notice error={apps.error ?? connect.error} />}
    </div>
  )
}

const Forget = ({
  title,
  path,
  apps,
  onClose,
}: {
  title: string
  path: string
  apps: UndeletedApp[]
  onClose: () => void
}) => {
  const forget = useMutation({
    mutationFn: () => request(path, 'POST'),
    onSuccess: async () => {
      await refresh()
      onClose()
    },
  })
  return (
    <Dialog title={title} onClose={onClose}>
      <div className="mb-4 grid gap-3 text-sm">
        <p>
          <strong>This does not delete anything in Slack.</strong> These apps stay in the workspace until
          someone deletes them there:
        </p>
        <ul className="grid gap-1">
          {apps.map((app) => (
            <li key={app.app_id ?? app.bot_id}>
              <AppLink app={app} />
            </li>
          ))}
        </ul>
        <p>You can't undo this, and Tanuki won't be able to delete them later.</p>
      </div>
      {forget.error && <Notice error={forget.error} />}
      <div className="flex gap-2 justify-end">
        <Button variant="ghost" onClick={onClose}>
          Cancel
        </Button>
        <Button variant="destructive" disabled={forget.isPending} onClick={() => forget.mutate()}>
          Forget, and leave in Slack
        </Button>
      </div>
    </Dialog>
  )
}

const AppLink = ({ app }: { app: UndeletedApp }) =>
  app.app_id ? (
    <a
      className="inline-flex items-center gap-1 underline"
      target="_blank"
      rel="noreferrer"
      href={slackAppSettings(app.app_id)}
    >
      {app.app_id} <ExternalLink size={14} />
    </a>
  ) : (
    <span>An app Slack never confirmed</span>
  )

const UndeletedApps = ({ team, workspace }: { team: SlackTeam; workspace: Workspace }) => {
  const [forgetting, setForgetting] = useState<UndeletedApp>()
  return (
    <section className="grid gap-3" aria-label="Apps waiting to be deleted">
      <h3 className="text-sm font-medium">Apps waiting to be deleted</h3>
      <p className="text-sm text-muted-foreground">
        Disconnected, but still in Slack. Update the workspace grant to try again, or delete them in
        Slack.
      </p>
      {team.undeleted_apps.map((app) => {
        const bot = workspace.bots.find((item) => item.id === app.bot_id)
        return (
          <div key={app.app_id ?? app.bot_id} className="grid gap-1 text-sm">
            <div className="flex flex-wrap items-center gap-3">
              <strong>{bot?.display_name ?? 'Deleted bot'}</strong>
              <AppLink app={app} />
              {app.app_id && app.failure_reason && (
                <Button
                  className="ml-auto text-destructive"
                  size="sm"
                  variant="ghost"
                  onClick={() => setForgetting(app)}
                >
                  Forget app
                </Button>
              )}
            </div>
            <p className={app.failure_reason ? 'text-destructive' : 'text-muted-foreground'}>
              {app.failure_reason ?? 'Asking Slack to delete it…'}
            </p>
          </div>
        )
      })}
      {forgetting?.app_id && (
        <Forget
          title={'Forget Slack app ' + forgetting.app_id + '?'}
          path={slackTeam(team.team_id) + '/apps/' + encodeURIComponent(forgetting.app_id) + '/forget'}
          apps={[forgetting]}
          onClose={() => setForgetting(undefined)}
        />
      )}
    </section>
  )
}

export const SlackPanel = ({ team, workspace }: { team: string; workspace: Workspace }) => {
  const [remove, setRemove] = useState(false)
  const [replace, setReplace] = useState(false)
  const [forget, setForget] = useState(false)
  const disconnect = useMutation({
    mutationFn: () => request(slackTeam(team), 'DELETE'),
    onSuccess: async () => {
      setRemove(false)
      await refresh()
    },
  })
  const teams = useQuery({
    queryKey: [...managementKey, slackTeams],
    queryFn: () => request<SlackTeam[]>(slackTeams),
    refetchInterval: (query) => {
      const known = query.state.data?.find((item) => item.team_id === team)
      return disconnect.isSuccess || known?.removing || known?.undeleted_apps.length
        ? pollInterval
        : false
    },
  })
  const current = teams.data?.find((item) => item.team_id === team)
  const removing = current?.removing ?? disconnect.isSuccess
  const undeleted = current?.undeleted_apps ?? []
  const gone = teams.isSuccess && !teams.isFetching && !current
  useEffect(() => {
    if (gone) {
      go('connections')
      void refresh()
    }
  }, [gone])
  return (
    <div className="grid gap-6">
      <div className="flex items-center gap-3">
        <MessageSquare />
        <h2>Slack · {team}</h2>
      </div>
      <div className="grid divide-y rounded-xl border bg-card [&>*]:px-4 [&>*]:py-3">
        {workspace.bots.map((bot) => (
          <SlackBot key={bot.id} bot={bot} team={team} removing={removing} />
        ))}
      </div>
      {teams.error && <Notice error={teams.error} retry={() => void teams.refetch()} />}
      {current && undeleted.length > 0 && <UndeletedApps team={current} workspace={workspace} />}
      {removing && (
        <p role="status" className="text-sm text-muted-foreground">
          Removing this workspace…
        </p>
      )}
      <div className="flex gap-2 flex-wrap border-t pt-5">
        <Button variant="outline" onClick={() => setReplace(true)}>
          Update workspace grant
        </Button>
        <Button variant="ghost" className="text-destructive" onClick={() => setRemove(true)}>
          {removing ? 'Try removing again' : 'Remove workspace'}
        </Button>
        {removing && undeleted.some((app) => app.failure_reason) && (
          <Button variant="ghost" className="text-destructive" onClick={() => setForget(true)}>
            Forget workspace
          </Button>
        )}
      </div>
      {forget && (
        <Forget
          title={'Forget Slack workspace ' + team + '?'}
          path={slackTeam(team) + '/forget'}
          apps={undeleted}
          onClose={() => setForget(false)}
        />
      )}
      {replace && (
        <Dialog title="Update Slack grant" onClose={() => setReplace(false)}>
          <SlackGrant
            onSaved={(id) => {
              setReplace(false)
              go('connections', 'slack', id)
            }}
          />
        </Dialog>
      )}
      {remove && (
        <Dialog title="Remove Slack workspace?" onClose={() => setRemove(false)}>
          <p className="mb-4 text-sm">
            Removing {team} disconnects all its bots and deletes their Slack apps, for everyone in the
            workspace.
          </p>
          {disconnect.error && <Notice error={disconnect.error} />}
          <div className="flex gap-2 justify-end">
            <Button variant="ghost" onClick={() => setRemove(false)}>
              Cancel
            </Button>
            <Button
              variant="destructive"
              disabled={disconnect.isPending}
              onClick={() => disconnect.mutate()}
            >
              Remove workspace
            </Button>
          </div>
        </Dialog>
      )}
    </div>
  )
}

export const SlackSetup = ({ bot }: { bot: Bot }) => {
  const teams = useResource<SlackTeam[]>(slackTeams)
  if (!teams.data) {
    return teams.error ? (
      <Notice error={teams.error} retry={() => void teams.refetch()} />
    ) : (
      <ListSkeleton label="Slack workspaces" count={1} />
    )
  }
  if (!teams.data.length) {
    return <SlackGrant onSaved={() => void teams.refetch()} />
  }
  return (
    <div className="grid gap-4">
      {teams.data.map((team) => (
        <section key={team.team_id} className="grid gap-3">
          <h3 className="text-sm font-medium">Slack · {team.team_id}</h3>
          <SlackBot bot={bot} team={team.team_id} removing={team.removing} />
        </section>
      ))}
    </div>
  )
}
