import { useQuery } from '@tanstack/react-query'
import { request, type Workspace } from '@/api'
import { href } from '@/navigation'
import { TeamThread } from '@/teams/TeamThread'
import { teamsKey, type Team } from '@/teams/teams'
import { Notice } from '@/ui/Notice'
import { MessagesSkeleton } from './MessagesSkeleton'

type Props = { workspace: Workspace; name: string; threadId: string }
export const TeamConversation = ({ workspace, name, threadId }: Props) => {
  const teams = useQuery({ queryKey: teamsKey, queryFn: () => request<Team[]>('/teams') })
  const team = teams.data?.find((found) => found.name === name)
  if (teams.isPending) {
    return (
      <div className="px-4 @lg:px-8">
        <MessagesSkeleton />
      </div>
    )
  }
  if (teams.error) {
    return <Notice error={teams.error} retry={() => void teams.refetch()} />
  }
  return team ? (
    <TeamThread workspace={workspace} team={team} id={threadId} back={href('chat')} narrowOnly />
  ) : (
    <Notice>You don’t have access to this team, or it has been removed.</Notice>
  )
}
