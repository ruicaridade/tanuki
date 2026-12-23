export type Memory = {
  id: string
  position: number
  conversation_id: string
  role: string
  text: string
  occurred_at: string
}

export type Fact = {
  id: string
  text: string
  learned_at: string
}
