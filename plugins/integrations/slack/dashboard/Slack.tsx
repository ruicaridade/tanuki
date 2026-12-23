import { ListSkeleton } from '@/ui/Loading'
import { useState } from 'react'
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
  slackTeams,
  useResource,
  type SlackApp,
  type SlackTeam,
} from './api'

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
          const team = await request<SlackTeam>(slackTeams, 'PUT', { refresh_token: token })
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

export const SlackBot = ({ bot, team }: { bot: Bot; team: string }) => {
  const path = slackApps(bot)
  const apps = useQuery({
    queryKey: [...managementKey, path],
    queryFn: () => request<SlackApp[]>(path),
    staleTime: 0,
    gcTime: 0,
    refetchInterval: (query) =>
      query.state.data?.some((item) => item.status === 'pending') ? 4000 : false,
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
        <Portrait bot={bot} size={36} />
        <strong className="truncate">{bot.display_name}</strong>
        <div className="ml-auto flex items-center gap-2">
          {app && <Badge variant="secondary">{label(app.status)}</Badge>}
          {apps.data && (!app || app.status === 'failed') && (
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
      {app?.failure_reason && <p className="text-sm text-destructive">{app.failure_reason}</p>}
      {(apps.error || connect.error) && <Notice error={apps.error ?? connect.error} />}
    </div>
  )
}

export const SlackPanel = ({ team, workspace }: { team: string; workspace: Workspace }) => {
  const [remove, setRemove] = useState(false)
  const [replace, setReplace] = useState(false)
  const disconnect = useMutation({
    mutationFn: () => request(slackTeams + '/' + encodeURIComponent(team), 'DELETE'),
    onSuccess: async () => {
      await refresh()
      go('connections')
    },
  })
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
      <div className="grid gap-4">
        {workspace.bots.map((bot) => (
          <SlackBot key={bot.id} bot={bot} team={team} />
        ))}
      </div>
      <div className="flex gap-2 flex-wrap border-t pt-5">
        <Button variant="outline" onClick={() => setReplace(true)}>
          Update workspace grant
        </Button>
        <Button variant="ghost" className="text-destructive" onClick={() => setRemove(true)}>
          Remove workspace
        </Button>
      </div>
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
            Removing {team} disconnects all its bots and removes their Slack apps. This affects everyone
            in the workspace.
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
          <SlackBot bot={bot} team={team.team_id} />
        </section>
      ))}
    </div>
  )
}
