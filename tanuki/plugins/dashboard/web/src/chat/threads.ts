import { base, botPath, type Bot } from '../api'
export type Thread = {
  id: string
  bot_id: string
  title: string
  archived: boolean
  last_message_id: string
  updated_at: string
}
export type Message = {
  id: string
  occurred_at: string
  text: string
  outcome: string | null
  reply: string | null
}
export type History = { thread: Thread; messages: Message[] }
export const threadPath = (bot: Bot) => base + botPath(bot) + '/threads'
export const threadKeys = {
  all: ['threads'] as const,
  list: (userId: string, params: string) => ['threads', userId, params] as const,
  messages: (userId: string, botId: string, id?: string) => ['thread', userId, botId, id] as const,
}
export const pageSize = 40
