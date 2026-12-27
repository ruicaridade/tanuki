import type { Message, Reply, Task } from './threads'

type Said =
  | { kind: 'person'; id: string; at: string; message: Message }
  | {
      kind: 'reply'
      id: string
      at: string
      message: Message
      reply: Reply
      tasks: Task[]
    }
  | { kind: 'state'; id: string; at: string; message: Message }
export type Entry = Said & { fresh: boolean }

const isWorking = (message: Message) => !message.outcome
const isAnswered = ({ outcome, replies }: Message) =>
  !!outcome?.endsWith('completed') && !!replies.length
const latestOf = (times: string[]) => times.reduce((a, b) => (Date.parse(b) > Date.parse(a) ? b : a))

export const readTimeline = (messages: Message[]): Entry[] => {
  const unfinished = messages.filter(isWorking)
  const working = unfinished.find(({ activity, replies }) => activity || replies.length) ?? unfinished[0]
  const said: Said[] = messages.map((message) => ({
    kind: 'person',
    id: message.id,
    at: message.occurred_at,
    message,
  }))
  for (const message of messages) {
    const answered = isAnswered(message)
    const last = message.replies.at(-1)
    for (const reply of message.replies) {
      const tasks = answered && reply === last ? message.tasks : []
      said.push({
        kind: 'reply',
        id: reply.id,
        at: reply.occurred_at,
        message,
        reply,
        tasks,
      })
    }
    if (isWorking(message) || answered || message.answered_by) {
      continue
    }
    const covered = messages.filter(({ answered_by }) => answered_by === message.id)
    const at = latestOf([message, ...covered, ...message.replies].map(({ occurred_at }) => occurred_at))
    said.push({ kind: 'state', id: message.id + '/state', at, message })
  }
  said.sort((a, b) => Date.parse(a.at) - Date.parse(b.at))
  if (working) {
    said.push({
      kind: 'state',
      id: working.id + '/state',
      at: working.occurred_at,
      message: working,
    })
  }
  return said.map((entry, index) => ({
    ...entry,
    fresh: index > 0 && said[index - 1]?.message.session_id !== entry.message.session_id,
  }))
}
