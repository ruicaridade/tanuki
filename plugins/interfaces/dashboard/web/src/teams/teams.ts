import { queryOptions } from '@tanstack/react-query'
import { request, type Bot } from '../api'

export type Member = { bot: string; role: string }
export type Team = {
  name: string
  purpose: string
  leader: string | null
  members: (Member & { display_name: string; description: string; removable: boolean })[]
  hidden_members: number
  editable: boolean
}
export type TeamDraft = { name: string; purpose: string; leader: string; members: Member[] }

export const teamsKey = ['teams']
export const teamsQuery = queryOptions({
  queryKey: teamsKey,
  queryFn: () => request<Team[]>('/teams'),
})
export const teamPath = (team: Team) => '/teams/' + encodeURIComponent(team.name)
export const joinable = (bot: Bot) => bot.can_join_teams && !bot.builtin
export const draftOf = (team?: Team): TeamDraft => ({
  name: team?.name ?? '',
  purpose: team?.purpose ?? '',
  leader: team?.leader ?? '',
  members: team?.members.map(({ bot, role }) => ({ bot, role })) ?? [],
})
export const changesTo = (team: Team, draft: TeamDraft) => {
  const saved = draftOf(team)
  return {
    name: draft.name.trim() === saved.name ? undefined : draft.name,
    purpose: draft.purpose.trim() === saved.purpose ? undefined : draft.purpose,
    leader: draft.leader === saved.leader ? undefined : draft.leader,
    members: draft.members.filter(
      ({ bot, role }) => saved.members.find((member) => member.bot === bot)?.role !== role.trim(),
    ),
    remove: saved.members
      .filter(({ bot }) => !draft.members.some((member) => member.bot === bot))
      .map(({ bot }) => bot),
  }
}
