import { useState } from 'react'
import { useMutation } from '@tanstack/react-query'
import { ArrowLeft, Trash2 } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { Textarea } from '@/components/ui/textarea'
import { client, Level, request, type Workspace } from '../api'
import { go, href } from '../navigation'
import { Dialog } from '../ui/Dialog'
import { DirectoryBack } from '../ui/Directory'
import { Notice } from '../ui/Notice'
import { Members } from './Members'
import { TeamThreads } from './TeamThreads'
import { teamLayout } from './TeamsSkeleton'
import { changesTo, draftOf, teamPath, teamsKey, type Team, type TeamDraft } from './teams'

type Props = { workspace: Workspace; team?: Team }
export const TeamPanel = ({ workspace, team }: Props) => {
  const [draft, setDraft] = useState(draftOf(team))
  const [deleting, setDeleting] = useState(false)
  const update = (changes: Partial<TeamDraft>) => setDraft({ ...draft, ...changes })
  const changed = !team || Object.values(changesTo(team, draft)).some((change) => change?.length)
  const locked = team && !team.editable
  const leader = workspace.bots.find((bot) => bot.name === draft.leader)
  const save = useMutation({
    mutationFn: () =>
      team
        ? request<Team>(teamPath(team), 'PATCH', changesTo(team, draft))
        : request<Team>('/teams', 'POST', draft),
    onSuccess: async (saved) => {
      const route = location.hash
      await client.invalidateQueries({ queryKey: teamsKey })
      if (route === location.hash) {
        go('teams', saved.name)
      }
    },
  })
  const remove = useMutation({
    mutationFn: (gone: Team) => request(teamPath(gone), 'DELETE'),
    onSuccess: async () => {
      await client.invalidateQueries({ queryKey: teamsKey })
      go('teams')
    },
  })
  const pending = save.isPending || remove.isPending
  const error = save.error ?? remove.error
  return (
    <div className={teamLayout}>
      <form
        className="grid gap-6"
        onSubmit={(event) => {
          event.preventDefault()
          save.mutate()
        }}
      >
        <DirectoryBack href={href('teams')} className="mb-0">
          <ArrowLeft size={16} />
          All teams
        </DirectoryBack>
        <h2 className="text-2xl tracking-tight wrap-anywhere">{team?.name ?? 'New team'}</h2>
        <Label>
          Name
          <Input
            required
            maxLength={50}
            disabled={pending || locked}
            placeholder="Website"
            value={draft.name}
            onChange={(event) => update({ name: event.target.value })}
          />
        </Label>
        <Label>
          Purpose
          <Textarea
            required
            rows={2}
            maxLength={500}
            disabled={pending || locked}
            placeholder="Which work should the leader bring to this team?"
            value={draft.purpose}
            onChange={(event) => update({ purpose: event.target.value })}
          />
        </Label>
        <section className="grid gap-3">
          <div>
            <h3 className="font-semibold">Members</h3>
            <p className="mt-1 text-sm leading-relaxed text-muted-foreground">
              The leader hands out work to the other members. Being on a team gives nobody access: a
              member only works for people who can use it.
            </p>
          </div>
          <Members
            workspace={workspace}
            team={team}
            draft={draft}
            disabled={pending}
            onChange={update}
          />
        </section>
        {leader && (
          <p className="text-sm text-muted-foreground">
            Limits come from the leader, <strong>{leader.display_name}</strong>.{' '}
            {leader.level === Level.Owner && (
              <a className="underline" href={href('bots', leader.name, 'permissions')}>
                Change them
              </a>
            )}
          </p>
        )}
        {error && <Notice error={error} />}
        <div className="flex items-center justify-between gap-3">
          <Button disabled={pending || !changed || (!team && !draft.leader)}>
            {team ? 'Save team' : 'Create team'}
          </Button>
          {team?.editable && (
            <Button
              type="button"
              variant="ghost"
              size="sm"
              className="text-destructive hover:text-destructive"
              disabled={pending}
              onClick={() => setDeleting(true)}
            >
              <Trash2 />
              Delete team
            </Button>
          )}
        </div>
        {team && deleting && (
          <Dialog title={'Delete ' + team.name + '?'} onClose={() => setDeleting(false)}>
            <p className="text-muted-foreground">
              The bots stay. Their leader can no longer hand them work through this team.
            </p>
            <div className="mt-6 flex justify-end gap-2">
              <Button type="button" variant="outline" onClick={() => setDeleting(false)}>
                Cancel
              </Button>
              <Button
                type="button"
                variant="destructive"
                onClick={() => {
                  setDeleting(false)
                  remove.mutate(team)
                }}
              >
                Delete team
              </Button>
            </div>
          </Dialog>
        )}
      </form>
      {team && <TeamThreads team={team} />}
    </div>
  )
}
