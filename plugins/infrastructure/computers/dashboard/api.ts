import { useQuery } from '@tanstack/react-query'
import { base, botPath, client, request, type Bot } from '@/api'

export type ComputerState = 'asleep' | 'waiting' | 'starting' | 'awake' | 'stopping'
export type IsolationLevel = 'container' | 'gvisor' | 'kata' | 'nitro'

export type Computer = {
  state: ComputerState
  changed_at: string | null
  level: IsolationLevel | null
  weak: boolean
  refusal: string | null
  problem: string | null
  disk_used: number | null
  disk_size: number | null
  disk_full: boolean
  background: number
  idle_seconds: number
  browser: boolean
  can_edit: boolean
}

export type FleetComputer = Pick<
  Computer,
  'state' | 'level' | 'disk_used' | 'disk_size' | 'background' | 'problem'
> & { bot: string; display_name: string }

export type Fleet = {
  levels: IsolationLevel[]
  weak: boolean
  problem: string | null
  awake: number
  waiting: number
  awake_limit: number
  computers: FleetComputer[]
  refused: { bot: string; display_name: string; needs: 'any' | 'sandbox' | 'vm' }[]
}

export type BrowserDetail = {
  help: { id: string; reason: string; created_at: string }[]
  controlled: boolean
}

export const states: Record<ComputerState, string> = {
  asleep: 'Asleep',
  waiting: 'Waiting for room',
  starting: 'Starting',
  awake: 'Awake',
  stopping: 'Going to sleep',
}

export const levels: Record<IsolationLevel, string> = {
  container: 'Container',
  gvisor: 'gVisor sandbox',
  kata: 'Kata virtual machine',
  nitro: 'Nitro virtual machine',
}

export const root = base + '/computers'
const queryKey = ['computers']
const changing: ComputerState[] = ['waiting', 'starting', 'stopping']

export const disk = ({ disk_used: used, disk_size: size }: Pick<Computer, 'disk_used' | 'disk_size'>) =>
  used === null || !size
    ? undefined
    : `${(used / 2 ** 30).toFixed(1)} of ${(size / 2 ** 30).toFixed(1)} GB`

export const useFleet = () =>
  useQuery({
    queryKey: [...queryKey, 'fleet'],
    queryFn: () => request<Fleet>(root),
    refetchInterval: 10_000,
  })

export const useComputer = (bot: Bot) =>
  useQuery({
    queryKey: [...queryKey, bot.name],
    queryFn: () => request<Computer>(root + botPath(bot)),
    refetchInterval: ({ state: { data } }) => (data && changing.includes(data.state) ? 2_000 : 10_000),
  })

export const useBrowser = (bot: Bot) =>
  useQuery({
    queryKey: [...queryKey, bot.name, 'browser'],
    queryFn: () => request<BrowserDetail>(root + botPath(bot) + '/browser'),
    refetchInterval: 5_000,
  })

export const change = async (bot: Bot, path: string, method: string, body?: unknown) => {
  await request(root + botPath(bot) + path, method, body)
  await client.invalidateQueries({ queryKey })
}
