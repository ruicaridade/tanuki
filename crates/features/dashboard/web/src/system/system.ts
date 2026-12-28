import { queryOptions } from '@tanstack/react-query'
import { label, request } from '../api'

type Kind = 'database' | 'plugin_host' | 'plugin' | 'worker' | 'computers' | 'sign_in'
type State =
  | { status: 'working'; note: string | null }
  | { status: 'not_working'; reason: string; next_step: string }
  | { status: 'not_set_up'; next_step: string }
export type Part = { kind: Kind; name: string | null; since: string | null } & State

const titles: Record<Kind, string> = {
  database: 'Database',
  plugin_host: 'Plugin host',
  plugin: 'Plugin',
  worker: 'Worker',
  computers: 'Computers',
  sign_in: 'Sign-in',
}
export const titleOf = ({ kind, name }: Part) => {
  if (!name) {
    return titles[kind]
  }
  return kind === 'plugin' ? label(name) : titles[kind] + ' · ' + label(name)
}
export const detailOf = (part: Part) => {
  switch (part.status) {
    case 'working':
      return part.note
    case 'not_working':
      return part.reason + ' ' + part.next_step
    case 'not_set_up':
      return part.next_step
  }
}
export const systemQuery = queryOptions({
  queryKey: ['system'],
  queryFn: () => request<Part[]>('/system'),
  refetchInterval: 15000,
})
