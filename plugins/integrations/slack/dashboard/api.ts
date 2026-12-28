import { base, botPath, type Bot } from '@/api'
export * from '@/connections/api'
export type UndeletedApp = {
  bot_id: string
  app_id: string | null
  failure_reason: string | null
}
export type SlackTeam = {
  team_id: string
  created_at: string
  removing: boolean
  unreachable_apps: number
  undeleted_apps: UndeletedApp[]
}
export type SlackApp = {
  team_id: string
  status: string
  app_id: string | null
  failure_reason: string | null
  needs_app_token: boolean
  connected_at: string | null
  connection_error: string | null
}

export const slackTeams = base + '/slack/workspaces'
export const slackApps = (bot: Bot) => base + '/slack' + botPath(bot) + '/apps'
export const slackTeam = (team: string) => slackTeams + '/' + encodeURIComponent(team)
export const slackAppSettings = (appId: string) =>
  'https://api.slack.com/apps/' + encodeURIComponent(appId)
