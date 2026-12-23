import { useQuery } from '@tanstack/react-query'
import { base, client, request } from '@/api'

export type ImessageBot = {
  name: string
  display_name: string
  ready: boolean
  problem: string | null
}

export type ImessageAccount = { handle: string; linked_at: string }

export type ImessageLink = { number: string; text: string; expires_at: string }

const imessage = base + '/imessage'
const queryKey = ['imessage']

export const useImessage = () =>
  useQuery({
    queryKey,
    queryFn: () => request<{ bots: ImessageBot[]; accounts: ImessageAccount[] }>(imessage),
    refetchOnWindowFocus: 'always',
  })
export const createLink = (bot: string, handle: string) =>
  request<ImessageLink>(imessage + '/bots/' + encodeURIComponent(bot) + '/links', 'POST', { handle })
export const unlink = async (handle: string) => {
  await request(imessage + '/accounts/' + encodeURIComponent(handle), 'DELETE')
  await client.invalidateQueries({ queryKey })
}
