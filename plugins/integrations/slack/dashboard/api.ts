import { base, botPath, type Bot } from '@/api'
export * from '@/connections/api'
export type SlackTeam = { team_id: string; created_at: string }
export type SlackApp = {
  team_id: string
  status: string
  install_url: string | null
  app_id: string | null
  failure_reason: string | null
}

export const slackTeams = base + '/slack/workspaces'
export const slackApps = (bot: Bot) => base + '/slack' + botPath(bot) + '/apps'
