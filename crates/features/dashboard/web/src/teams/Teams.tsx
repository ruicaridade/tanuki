import { Suspense, useState } from 'react'
import { useQuery } from '@tanstack/react-query'
import { Plus, UsersRound } from 'lucide-react'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import type { Workspace } from '../api'
import { href } from '../navigation'
import { Notice } from '../ui/Notice'
import { PageActions, PageCrumb, PageToolbar } from '../ui/PageHeader'
import { Portrait } from '../ui/Portrait'
import { Row, RowGroup, RowMeta, RowsSkeleton } from '../ui/Rows'
import { SearchInput } from '../ui/SearchInput'
import { teamPanel, teamThread } from './panels'
import { TeamsSkeleton } from './TeamsSkeleton'
import { teamsQuery } from './teams'

type Props = { workspace: Workspace; item?: string; action?: string }
export const Teams = ({ workspace, item, action }: Props) => {
  const [search, setSearch] = useState('')
  const teams = useQuery(teamsQuery)
  const found = teams.data ?? []
  if (action === 'create') {
    return (
      <>
        <PageCrumb>New team</PageCrumb>
        <Suspense fallback={<TeamsSkeleton item="new" />}>
          <teamPanel.component key="create" workspace={workspace} />
        </Suspense>
      </>
    )
  }
  if (item) {
    const active = found.find((team) => team.name === item)
    return (
      <>
        <PageCrumb>
          {action ? (
            <a
              className="truncate text-muted-foreground hover:text-foreground"
              href={href('teams', item)}
            >
              {item}
            </a>
          ) : (
            <span className="truncate">{item}</span>
          )}
        </PageCrumb>
        <Suspense fallback={<TeamsSkeleton item={item} />}>
          {active && action ? (
            <teamThread.component
              key={active.name + action}
              workspace={workspace}
              team={active}
              id={action}
              back={href('teams', active.name)}
            />
          ) : active ? (
            <teamPanel.component key={JSON.stringify(active)} workspace={workspace} team={active} />
          ) : teams.isPending ? (
            <TeamsSkeleton item={item} />
          ) : teams.error ? (
            <Notice error={teams.error} retry={() => void teams.refetch()} />
          ) : (
            <Notice>You don’t have access to this team, or it has been removed.</Notice>
          )}
        </Suspense>
      </>
    )
  }

  const term = search.trim().toLowerCase()
  const shown = found.filter((team) => (team.name + ' ' + team.purpose).toLowerCase().includes(term))
  return (
    <>
      <PageActions>
        <Button size="sm" asChild>
          <a href={href('teams', 'new', 'create')}>
            <Plus />
            New team
          </a>
        </Button>
      </PageActions>
      <PageToolbar>
        <SearchInput
          className="max-w-64"
          aria-label="Search teams"
          placeholder="Search teams…"
          value={search}
          onChange={(event) => setSearch(event.target.value)}
        />
      </PageToolbar>
      {teams.isPending && <RowsSkeleton label="teams" />}
      {teams.error && <Notice error={teams.error} retry={() => void teams.refetch()} />}
      {shown.length > 0 && (
        <RowGroup title="Teams" count={shown.length}>
          {shown.map((team) => (
            <Row key={team.name} href={href('teams', team.name)}>
              <UsersRound aria-hidden className="size-4 shrink-0 text-muted-foreground" />
              <span className="max-w-[45%] shrink-0 truncate font-medium">{team.name}</span>
              <span className="min-w-0 flex-1 truncate text-muted-foreground">{team.purpose}</span>
              <Badge variant="secondary" className="max-sm:hidden">
                {team.members.find((member) => member.bot === team.leader)?.display_name ?? 'Leader'}{' '}
                leads
              </Badge>
              <span aria-hidden className="flex -space-x-1.5 max-sm:hidden">
                {team.members.slice(0, 4).map((member) => {
                  const bot = workspace.bots.find(({ name }) => name === member.bot)
                  return bot && <Portrait key={bot.id} bot={bot} size={20} />
                })}
              </span>
              <RowMeta className="w-6 text-right" title="Members">
                {team.members.length + team.hidden_members}
              </RowMeta>
            </Row>
          ))}
        </RowGroup>
      )}
      {teams.data && !shown.length && (
        <Notice>
          <UsersRound aria-hidden className="size-7 stroke-[1.5]" />
          {found.length ? 'No matching teams.' : 'Create a team so one bot can hand work to the others.'}
        </Notice>
      )}
    </>
  )
}
