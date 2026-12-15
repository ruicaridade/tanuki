export * from '@/api'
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
