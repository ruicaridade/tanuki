import { useEffect, useState } from 'react'
import { useQuery } from '@tanstack/react-query'
import type { Workspace } from '@/api'
import { href } from '@/navigation'
import { teamsQuery } from '@/teams/teams'
import { Notice } from '@/ui/Notice'
import { Conversation } from './Conversation'
import { MessagesSkeleton } from './MessagesSkeleton'
import { PreviousConversation, PreviousList } from './Previous'
import { teamOf } from './teamItem'
import { placeKey, type Place } from './threads'
import { useAudience } from './useAudience'

type Props = { workspace: Workspace; name?: string; threadId?: string }
export const Chat = ({ workspace, name, threadId }: Props) => {
  const [drafts, setDrafts] = useState<Record<string, string>>({})
  const [audience, setPrivate] = useAudience(workspace.user.id, name)
  const teamName = teamOf(name)
  const teams = useQuery({ ...teamsQuery, enabled: !!teamName })
  const team = teams.data?.find((found) => found.name === teamName)
  const botName = teamName ? team?.leader : name
  const bot = workspace.bots.find((found) => found.name === botName)
  const first = workspace.bots[0]?.name
  useEffect(() => {
    if (!name) {
      location.replace(first ? href('chat', first) : href('bots'))
    }
  }, [name, first])
  if (!name) {
    return null
  }
  if (teamName && teams.isPending) {
    return (
      <div className="px-4 md:px-8">
        <MessagesSkeleton />
      </div>
    )
  }
  if (teamName && teams.error) {
    return <Notice error={teams.error} retry={() => void teams.refetch()} />
  }
  if (!bot) {
    return (
      <Notice>
        {team
          ? 'You can’t use the leader of this team.'
          : 'This was removed, or you don’t have access to it.'}
      </Notice>
    )
  }
  if (!team && threadId === 'previous') {
    return <PreviousList bot={bot} workspace={workspace} />
  }
  if (!team && threadId) {
    return <PreviousConversation key={threadId} bot={bot} workspace={workspace} id={threadId} />
  }
  const place: Place = { bot, team, audience }
  const key = placeKey(place)
  return (
    <Conversation
      key={key}
      place={place}
      workspace={workspace}
      draft={drafts[key] ?? ''}
      onDraft={(text) => setDrafts((current) => ({ ...current, [key]: text }))}
      onPrivate={setPrivate}
    />
  )
}
