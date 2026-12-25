import { teamPath, type Team } from './teams'

export type ThreadSummary = {
  id: string
  team: string
  title: string
  started_at: string
  updated_at: string
  working: boolean
}
export type ThreadBot = { bot: string; display_name: string }
export type EntryKind = 'message' | 'reply' | 'task' | 'check' | 'question'
export type EntryStatus =
  'queued' | 'running' | 'waiting' | 'completed' | 'failed' | 'skipped' | 'stopped'
export type Entry = {
  id: string
  at: string
  kind: EntryKind
  message_id: string | null
  reply_to: string | null
  person: string | null
  from: ThreadBot | null
  to: ThreadBot | null
  text: string
  status: EntryStatus | null
  reason: string | null
  awaiting_approval: boolean
}
export type TeamThread = {
  id: string
  team: string
  title: string
  working: boolean
  leader: string
  reachable: ThreadBot[]
  entries: Entry[]
}

export const joinedThreadsKey = ['team-threads', 'joined']
export const summariesPerPage = 20
export const entriesPerPage = 50
export const untitled = 'Work you don’t have access to'
export const threadsPath = (team: Team) => teamPath(team) + '/threads'
export const threadKey = (team: Team, id: string) => ['team-thread', team.name, id]

const unsettled = ['queued', 'running', 'waiting'] as const
export type Pending = (typeof unsettled)[number]
const pendingOf = (entry: Entry) => unsettled.find((status) => status === entry.status)
export const isActive = (thread: TeamThread) =>
  thread.working || thread.entries.some((entry) => !!pendingOf(entry))

export type Message = {
  id: string
  at: string
  author: string
  name: string
  bot?: string
  own: boolean
  to: ThreadBot[]
  text: string
  quoted?: { name: string; text: string }
  check: boolean
  failed: boolean
  problems: string[]
}
export type Typing = ThreadBot & { status: Pending; awaitingApproval: boolean }

const needsInput = /\n\[NEEDS_INPUT\]\s*$/
const reasons: Record<string, string> = {
  access_denied: 'someone in this thread can’t use it',
  bot_missing: 'it no longer exists',
  too_many_waiting: 'you have too many requests waiting',
}
const isCopy = (entry: Entry) => !!entry.from && entry.from.bot === entry.to?.bot
const nameOf = (entry: Entry) => {
  if (!entry.from) {
    return entry.person ?? 'Someone'
  }
  return entry.kind === 'reply' && isCopy(entry)
    ? 'A copy of ' + entry.from.display_name
    : entry.from.display_name
}
const problemOf = ({ status, reason, to }: Entry) => {
  const name = to?.display_name ?? 'The bot'
  if (status === 'failed') {
    return name + ' couldn’t answer' + (reason ? ': ' + (reasons[reason] ?? reason) : '')
  }
  if (status === 'stopped') {
    return name + ' was stopped'
  }
  return status === 'skipped' ? name + ' didn’t start: the budget is used up' : undefined
}

export const readMessages = (entries: Entry[], email: string) => {
  const known = new Map(entries.map((entry) => [entry.id, entry]))
  const answered = new Set(
    entries.filter(({ kind }) => kind === 'reply').map(({ reply_to }) => reply_to),
  )
  const messages: Message[] = []
  let sent = ''
  for (const entry of entries) {
    const problem = answered.has(entry.id) || entry.kind === 'reply' ? undefined : problemOf(entry)
    const last = messages.at(-1)
    if (last && entry.message_id && sent === entry.message_id) {
      last.to.push(...(entry.to ? [entry.to] : []))
      last.problems.push(...(problem ? [problem] : []))
      continue
    }
    sent = entry.message_id ?? ''
    const quoted = known.get(entry.reply_to ?? '')
    messages.push({
      id: entry.id,
      at: entry.at,
      author: entry.from ? nameOf(entry) + entry.from.bot : (entry.person ?? ''),
      name: nameOf(entry),
      bot: entry.from?.bot,
      own: !entry.from && entry.person === email,
      to: entry.kind === 'reply' || !entry.to ? [] : [entry.to],
      text: entry.text.replace(needsInput, ''),
      quoted:
        quoted && quoted.text !== last?.text ? { name: nameOf(quoted), text: quoted.text } : undefined,
      check: entry.kind === 'check',
      failed: entry.kind === 'reply' && entry.status === 'failed',
      problems: problem ? [problem] : [],
    })
  }
  return messages
}

const urgency = ['running', 'waiting', 'queued']
export const readTyping = (entries: Entry[]) => {
  const typing = new Map<string, Typing>()
  for (const entry of entries) {
    const status = pendingOf(entry)
    if (!status || !entry.to) {
      continue
    }
    const held = typing.get(entry.to.bot)
    if (
      !held ||
      entry.awaiting_approval ||
      (!held.awaitingApproval && urgency.indexOf(status) < urgency.indexOf(held.status))
    ) {
      typing.set(entry.to.bot, { ...entry.to, status, awaitingApproval: entry.awaiting_approval })
    }
  }
  return [...typing.values()]
}

const tones = [
  { name: 'text-violet-700 dark:text-violet-300', bubble: 'bg-violet-100/70 dark:bg-violet-950/60' },
  { name: 'text-emerald-700 dark:text-emerald-300', bubble: 'bg-emerald-100/70 dark:bg-emerald-950/60' },
  { name: 'text-sky-700 dark:text-sky-300', bubble: 'bg-sky-100/70 dark:bg-sky-950/60' },
  { name: 'text-amber-800 dark:text-amber-300', bubble: 'bg-amber-100/70 dark:bg-amber-950/60' },
  { name: 'text-fuchsia-700 dark:text-fuchsia-300', bubble: 'bg-fuchsia-100/70 dark:bg-fuchsia-950/60' },
  { name: 'text-teal-700 dark:text-teal-300', bubble: 'bg-teal-100/70 dark:bg-teal-950/60' },
  { name: 'text-indigo-700 dark:text-indigo-300', bubble: 'bg-indigo-100/70 dark:bg-indigo-950/60' },
  { name: 'text-lime-800 dark:text-lime-300', bubble: 'bg-lime-100/70 dark:bg-lime-950/60' },
] as const
const plain = { name: 'text-muted-foreground', bubble: 'bg-muted' }
export const toneOf = (team: Team, bot?: string) => {
  const position = team.members.findIndex((member) => member.bot === bot)
  return tones[position % tones.length] ?? plain
}
