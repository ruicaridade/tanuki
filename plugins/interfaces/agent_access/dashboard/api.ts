import { useQuery } from '@tanstack/react-query'
import { base, client, request } from '@/api'

export type AgentToken = {
  id: string
  name: string
  can_approve: boolean
  created_at: string
  expires_at: string
}

export type AgentTokenSecret = { id: string; token: string; expires_at: string }

const tokens = base + '/agent-tokens'
const queryKey = ['agentTokens']

export const endpoint = window.location.origin + '/plugins/agent_access/mcp'
export const expiry = (token: { expires_at: string }) =>
  new Date(token.expires_at).toLocaleDateString(undefined, { dateStyle: 'medium' })
export const reload = () => client.invalidateQueries({ queryKey })
export const useAgentTokens = () => useQuery({ queryKey, queryFn: () => request<AgentToken[]>(tokens) })
export const createToken = (name: string, days: number, canApprove: boolean) =>
  request<AgentTokenSecret>(tokens, 'POST', { name, days, can_approve: canApprove })
export const revokeToken = (id: string) => request(tokens + '/' + id, 'DELETE')
