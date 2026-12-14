import { QueryClient, useInfiniteQuery, useQuery } from '@tanstack/react-query'

export enum Level {
  Use = 'use',
  Edit = 'edit',
  Owner = 'owner',
}
export type Avatar = {
  animal: string
  color: string
  eyes: string
  mouth: string | null
  hat: string | null
  glasses: string | null
  extra: string | null
}
export type Bot = {
  id: string
  name: string
  display_name: string
  description: string
  level: Level
  builtin: boolean
  model_id: string
  config: { thinking: string; builtin_tools: string[] }
  avatar: Avatar
  portrait: string
  tools: string[]
  connections: string[]
}
export type Workspace = {
  logout_path: string | null
  user: { email: string; admin: boolean; id: string }
  bots: Bot[]
  models: { name: string; id: string }[]
  default_model: string
  tools: string[]
  plugins: string[]
  destinations: Record<string, string>
  actions: Record<
    string,
    {
      label: string | null
      title_label: string | null
      requires_connection: boolean
      returns_result: boolean
    }
  >
  workflow_code: {
    isolation: 'isolated' | 'local'
    network: boolean
    timeout_seconds: number
  } | null
  triggers: {
    plugin: string
    event_type: string
    fields: string[]
    scope: 'bot' | 'personal' | 'workspace' | null
    boolean_fields: string[]
    reply: boolean
    reply_result: boolean
    requires_connection: boolean
    external_delivery: boolean
  }[]
}
export type Turn = {
  id: string
  bot_id: string
  trigger: string
  private: boolean
  source: string
  occurred_at: string
  completed_at: string | null
  outcome: string | null
  prompt: string | null
  usage: {
    requests: number
    input_tokens: number
    cache_read_tokens: number
    cache_write_tokens: number
    output_tokens: number
    cost_usd: string | null
    tool_calls: number
  } | null
  correlation_id: string
  origin_id: string
  subscription_id: string | null
}
export type UsageTotals = {
  turns: number
  metered: number
  priced: number
  input_tokens: number
  output_tokens: number
  cost_usd: string | null
}
export type UsageReport = {
  total: UsageTotals
  bots: (UsageTotals & { bot_id: string })[]
}
export type Change = Pick<Turn, 'id' | 'bot_id' | 'occurred_at' | 'correlation_id'> & { type: string }
export type Memory = {
  id: string
  position: number
  conversation_id: string
  role: string
  text: string
  occurred_at: string
}
export type Condition = { field: string; operator: string; value: string | boolean | null }
export enum WorkflowOrigin {
  User = 'user',
  Bot = 'bot',
  System = 'system',
}
export type Subscription = {
  origin: WorkflowOrigin
  id: string
  event_type: string
  instruction: string | null
  filter: { conditions: Condition[]; in_conversation: boolean }
  delivery: string
  expires_at: string | null
  created_at: string
}
type Position = { id: string; x: number; y: number }
export type AgentStep = Position & {
  kind: 'agent'
  bot_id: string
  instruction: string
  inputs: string[]
}
export type CodeStep = Position & {
  kind: 'code'
  policy: NonNullable<Workspace['workflow_code']>
  source: string
  inputs: string[]
}
export type OutputStep = Position & {
  kind: 'output'
  delivery: 'activity' | 'notification' | 'origin' | 'plugin'
  plugin?: string
  target?: string
  title: string
  inputs: string[]
}
export type WorkflowStep = (Position & { kind: 'trigger' }) | AgentStep | OutputStep | CodeStep
export type Workflow = {
  draft: boolean
  bot_id: string
  subscription: Subscription
  layout: {
    graph: { steps: WorkflowStep[] } | null
    title: string
    positions: number[]
    destination: string | null
  } | null
}
export const base = '/plugins/dashboard'
export const botPath = (bot: Bot) => '/bots/' + encodeURIComponent(bot.name)
export const editable = (bot: Bot) => bot.level !== Level.Use
export const label = (name: string) =>
  ({
    api: 'Dashboard',
    google_drive: 'Google Drive',
    github: 'GitHub',
    oidc: 'Single sign-on',
    schedules: 'Schedule',
    slack: 'Slack',
    bedrock: 'Bedrock',
    linear: 'Linear',
    code_interpreter: 'Code interpreter',
    datadog: 'Datadog',
    sentry: 'Sentry',
  })[name] ?? name.replaceAll(/[._]/g, ' ').replace(/^./, (c) => c.toUpperCase())
export const modelName = (workspace: Workspace, bot: Bot) =>
  workspace.models.find((item) => item.id === bot.model_id)?.name ?? bot.model_id
export const dateTime = (iso: string) =>
  new Date(iso).toLocaleString(undefined, {
    month: 'short',
    day: 'numeric',
    hour: 'numeric',
    minute: '2-digit',
  })
export const timeAgo = (iso: string) => {
  const seconds = (Date.now() - Date.parse(iso)) / 1000
  if (seconds < 60) {
    return 'Just now'
  }
  if (seconds < 3600) {
    return Math.floor(seconds / 60) + 'm ago'
  }
  if (seconds < 86400) {
    return Math.floor(seconds / 3600) + 'h ago'
  }
  if (seconds < 604800) {
    return Math.floor(seconds / 86400) + 'd ago'
  }
  return dateTime(iso)
}
export class ApiError extends Error {
  readonly status: number
  constructor(status: number, message: string) {
    super(message)
    this.status = status
  }
}
let token = ''
export const setToken = (value: string) => {
  token = value
}
export const hasToken = () => token.length > 0
export const client = new QueryClient({
  defaultOptions: {
    queries: { staleTime: 15000, retry: (count, error) => !(error instanceof ApiError) && count < 2 },
    mutations: { retry: false },
  },
})
client.setQueryDefaults(['skillDraft'], { gcTime: Infinity })

export const request = async <T>(url: string, method = 'GET', body?: unknown): Promise<T> => {
  const payload = body instanceof Blob ? body : body ? JSON.stringify(body) : undefined
  const response = await fetch(url, {
    method,
    cache: url === base + '/workspace' ? 'default' : 'no-store',
    signal: AbortSignal.timeout(20000),
    headers: {
      ...(token ? { Authorization: 'Bearer ' + token } : {}),
      ...(typeof payload === 'string' ? { 'Content-Type': 'application/json' } : {}),
    },
    body: payload,
  })
  if (!response.ok) {
    const data = await response.json().catch(() => null)
    const detail = data?.detail
    if (response.status === 401 && !url.startsWith(base + '/workspace')) {
      void client.invalidateQueries({ queryKey: keys.workspace })
    }
    throw new ApiError(
      response.status,
      typeof detail === 'string'
        ? detail
        : (detail?.[0]?.msg ?? 'Unable to complete that request. Please try again.'),
    )
  }
  if (response.status === 204) {
    return Promise.resolve<T>(undefined as T)
  }
  return response.json()
}
export const keys = {
  workspace: ['workspace'],
  workflows: ['workflows'],
  turns: ['turns'],
  profile: (name: string) => ['profile', name],
  skillDraft: (botId: string) => ['skillDraft', botId],
  skills: (botId: string) => ['skills', botId],
}
export const useWorkflows = (enabled: boolean) =>
  useQuery({
    enabled,
    queryKey: keys.workflows,
    queryFn: () => request<Workflow[]>(base + '/workflows'),
  })
export const usePages = <T extends { id: string }>(
  key: string,
  url: string,
  count = 40,
  live = false,
  enabled = true,
) => {
  return useInfiniteQuery({
    enabled,
    queryKey: [key, url],
    initialPageParam: '',
    queryFn: ({ pageParam }) =>
      request<T[]>(url + (pageParam ? (url.includes('?') ? '&' : '?') + 'before=' + pageParam : '')),
    getNextPageParam: (page) => (page.length === count ? page.at(-1)?.id : undefined),
    refetchInterval: live ? (query) => (query.state.dataUpdateCount === 1 ? 2000 : 12000) : false,
  })
}
