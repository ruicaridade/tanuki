import { useState } from 'react'
import { useQuery } from '@tanstack/react-query'
import { Plus, UsersRound } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { useWideLayout } from '@/hooks/useWideLayout'
import { request, type Workspace } from '../api'
import { href } from '../navigation'
import {
  Detail,
  Directory,
  DirectoryHeader,
  DirectoryItem,
  DirectoryList,
  SplitView,
} from '../ui/Directory'
import { CardSkeleton, ListSkeleton } from '../ui/Loading'
import { Notice } from '../ui/Notice'
import { SearchInput } from '../ui/SearchInput'
import { TeamPanel } from './TeamPanel'
import { TeamThread } from './TeamThread'
import { teamLayout } from './TeamsSkeleton'
import { teamsKey, type Team } from './teams'

type Props = { workspace: Workspace; item?: string; action?: string }
export const Teams = ({ workspace, item, action }: Props) => {
  const sideBySide = useWideLayout()
  const [search, setSearch] = useState('')
  const teams = useQuery({ queryKey: teamsKey, queryFn: () => request<Team[]>('/teams') })
  const found = teams.data ?? []
  const term = search.trim().toLowerCase()
  const shown = found.filter((team) => (team.name + ' ' + team.purpose).toLowerCase().includes(term))
  const creating = action === 'create'
  const active = creating
    ? undefined
    : item
      ? found.find((team) => team.name === item)
      : sideBySide
        ? found[0]
        : undefined
  return (
    <SplitView showDetail={!!item}>
      <Directory aria-label="Team directory">
        <DirectoryHeader>
          <div className="flex items-center justify-between gap-2">
            <h1>
              Teams{' '}
              <span className="ml-1 align-middle text-sm font-medium text-muted-foreground">
                {found.length}
              </span>
            </h1>
            <Button size="sm" asChild>
              <a href={href('teams', 'new', 'create')}>
                <Plus />
                New team
              </a>
            </Button>
          </div>
          <SearchInput
            aria-label="Search teams"
            placeholder="Search teams…"
            value={search}
            onChange={(event) => setSearch(event.target.value)}
          />
        </DirectoryHeader>
        <DirectoryList>
          {teams.isPending && <ListSkeleton label="teams" />}
          {teams.error && <Notice error={teams.error} retry={() => void teams.refetch()} />}
          {shown.map((team) => (
            <DirectoryItem
              key={team.name}
              href={href('teams', team.name)}
              aria-current={active === team ? 'page' : undefined}
            >
              <span className="grid size-10 shrink-0 place-items-center rounded-xl bg-muted text-muted-foreground">
                <UsersRound size={18} aria-hidden />
              </span>
              <div className="min-w-0 flex-1">
                <strong>{team.name}</strong>
                <small>{team.purpose}</small>
              </div>
            </DirectoryItem>
          ))}
          {teams.data && !shown.length && (
            <Notice>
              {found.length
                ? 'No matching teams.'
                : 'Create a team so one bot can hand work to the others.'}
            </Notice>
          )}
        </DirectoryList>
      </Directory>
      <Detail
        className={action && !creating ? undefined : '[scrollbar-gutter:stable]'}
        aria-label={action && !creating ? 'Team thread' : 'Team settings'}
      >
        {active && action ? (
          <TeamThread
            key={active.name + action}
            workspace={workspace}
            team={active}
            id={action}
            back={href('teams', active.name)}
          />
        ) : creating || active ? (
          <TeamPanel
            key={active ? JSON.stringify(active) : 'create'}
            workspace={workspace}
            team={active}
          />
        ) : (
          item &&
          (teams.isPending ? (
            <div className={teamLayout}>
              <CardSkeleton label="team" />
            </div>
          ) : (
            <Notice>You don’t have access to this team, or it has been removed.</Notice>
          ))
        )}
      </Detail>
    </SplitView>
  )
}
