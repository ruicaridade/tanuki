import { useQuery } from '@tanstack/react-query'
import { base, client, request } from '@/api'

export type TelegramBot = {
  name: string
  display_name: string
  username: string | null
  problem: string | null
}

export type TelegramAccount = { telegram_id: string; name: string; linked_at: string }

const telegram = base + '/telegram'
const queryKey = ['telegram']

export const useTelegram = () =>
  useQuery({
    queryKey,
    queryFn: () => request<{ bots: TelegramBot[]; accounts: TelegramAccount[] }>(telegram),
    refetchOnWindowFocus: 'always',
  })
export const createLink = (bot: string) =>
  request<{ url: string; expires_at: string }>(
    telegram + '/bots/' + encodeURIComponent(bot) + '/links',
    'POST',
  )
export const unlink = async (id: string) => {
  await request(telegram + '/accounts/' + id, 'DELETE')
  await client.invalidateQueries({ queryKey })
}
