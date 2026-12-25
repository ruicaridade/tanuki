import { useQuery } from '@tanstack/react-query'
import { botPath, client, request, type Bot } from '@/api'

export type Decision = 'allow' | 'approval' | 'deny'
export type Rules = { app: string; reads: Decision; writes: Decision; tools: Record<string, Decision> }
export type App = {
  rules: Rules
  accounts: { id: string; name: string | null }[]
  problem: string | null
}
export type Apps = { apps: App[]; suggested: string[]; problem: string | null; may_connect: boolean }
type Permission = { name: string; plugin: string; decision: Decision }

const root = '/plugins/composio'
const queryKey = ['composio']

export const ruleName = (app: string, rule: string) => `composio.${app}.${rule}`

export const useApps = (bot: Bot) =>
  useQuery({
    queryKey: [...queryKey, bot.id],
    queryFn: () => request<Apps>(root + botPath(bot) + '/apps'),
  })

export const useSwitchedOff = (bot: Bot) =>
  useQuery({
    queryKey: ['permissions', bot.id],
    queryFn: () => request<Permission[]>(botPath(bot) + '/permissions'),
    select: (permissions) =>
      permissions
        .filter(({ name, decision }) => name.startsWith('composio_') && decision === 'deny')
        .map(({ name }) => name),
  })

const refresh = (bot: Bot) =>
  Promise.all(
    [queryKey, ['permissions', bot.id], ['approvals', bot.id]].map((key) =>
      client.invalidateQueries({ queryKey: key }),
    ),
  )

const permission = (bot: Bot, name: string) => botPath(bot) + '/permissions/' + encodeURIComponent(name)

export const setRules = async (bot: Bot, rules: Record<string, Decision | null>) => {
  try {
    for (const [name, decision] of Object.entries(rules)) {
      await (decision
        ? request(permission(bot, name), 'PUT', { decision })
        : request(permission(bot, name), 'DELETE'))
    }
  } finally {
    await refresh(bot)
  }
}

export const createLink = (bot: Bot, app: string) =>
  request<{ url: string }>(root + botPath(bot) + '/apps/' + encodeURIComponent(app) + '/links', 'POST')
