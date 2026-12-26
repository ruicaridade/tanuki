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
        Use a Slack app configuration token from the workspace you want to manage. This adds the
        workspace or replaces its existing grant.
      </p>
      {error && <Notice error={error} />}
      <Button className="justify-self-start" disabled={saving}>
        Connect workspace
      </Button>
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
    refetchInterval: (query) =>
      query.state.data?.some((item) => ['pending', awaitingDeletion].includes(item.status))
        ? pollInterval
        : false,
  })
  const app = apps.data?.find((item) => item.team_id === team)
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
          {app && <Badge variant="secondary">{label(app.status)}</Badge>}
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
          {app?.install_url && (
            <Button asChild size="sm">
              <a target="_blank" rel="noreferrer" href={app.install_url}>
                Install in Slack <ExternalLink />
              </a>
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
      {app?.failure_reason && app.status !== awaitingDeletion && (
        <p className="text-sm text-destructive">{app.failure_reason}</p>
      )}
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
          <strong>This does not delete anything in Slack.</strong> Tanuki stops trying and removes its
          record, but these apps stay in the workspace until someone deletes them in Slack:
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
        These apps can no longer read or post through Tanuki, but Slack still has them. If Slack refuses,
        update the workspace grant to try again or delete the app in Slack.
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
      <p className="text-muted-foreground text-sm">
        Each bot has its own Slack app. Create the app, then have a workspace admin complete the
        installation in Slack.
      </p>
      <div className="grid divide-y rounded-xl border bg-card [&>*]:px-4 [&>*]:py-3">
        {workspace.bots.map((bot) => (
          <SlackBot key={bot.id} bot={bot} team={team} removing={removing} />
        ))}
      </div>
      {teams.error && <Notice error={teams.error} retry={() => void teams.refetch()} />}
      {current && undeleted.length > 0 && <UndeletedApps team={current} workspace={workspace} />}
      {removing && (
        <p role="status" className="text-sm text-muted-foreground">
          This workspace is being removed. It disappears from Tanuki once Slack has deleted its apps.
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
            Removing {team} disconnects all its bots at once and asks Slack to delete their apps. This
            affects everyone in the workspace. If Slack refuses, the apps stay listed here until you try
            again or forget them.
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
