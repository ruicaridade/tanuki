import { Button } from '@/components/ui/button'
import { SelectItem } from '@/components/ui/select'
import { SelectField } from '@/ui/SelectField'
import { SearchInput } from '@/ui/SearchInput'
import { lazy, Suspense, useState } from 'react'
import { Activity, Bot, Check, ChevronDown, Clock, Mail, Zap } from 'lucide-react'
import { label, type Workspace } from '../api'
import { schedule } from './workflow'

const loadDialog = () => import('../ui/Dialog').then((m) => ({ default: m.Dialog }))
const Dialog = lazy(loadDialog)

export type Trigger = Workspace['triggers'][number]
const titles: Record<string, string> = {
  [schedule]: 'Schedule',
  'bot.updated': 'Bot profile updated',
  'bot.created': 'Bot created',
  'bot.deleted': 'Bot deleted',
  'api.message.received': 'Message sent by me',
  'dashboard.thread.created': 'Chat started by me',
  'dashboard.thread.updated': 'Chat updated by me',
  'dashboard.notification.delivered': 'Notification received by me',
  'tanuki.started': 'Tanuki started',
  'slack.message.received': 'New Slack message',
}
const source = (t: Trigger) => {
  if (t.event_type.startsWith('bot.turn.')) {
    return 'Bot activity'
  }
  if (t.plugin === 'bot') {
    return 'Bots'
  }
  if (t.plugin === 'api' || t.plugin === 'dashboard') {
    return 'Dashboard'
  }
  if (t.plugin === 'user' || t.plugin === 'connection') {
    return 'Workspace'
  }
  return label(t.plugin)
}
export const triggerTitle = (t: Trigger) =>
  titles[t.event_type] ??
  label(
    ['user', 'connection'].includes(t.plugin)
      ? t.event_type
      : t.event_type.split('.').slice(1).join('.') || t.event_type,
  )
const icon = (t: Trigger) =>
  t.event_type === schedule
    ? Clock
    : t.event_type.startsWith('bot.turn.')
      ? Activity
      : t.plugin === 'bot'
        ? Bot
        : t.plugin === 'api'
          ? Mail
          : Zap

const hints: Record<string, string> = {
  [schedule]: 'At a time you choose',
  'bot.turn.requested': 'When a bot receives a task',
  'bot.turn.completed': 'When a bot finishes a task, even without a reply',
  'bot.turn.failed': 'When a bot can’t finish a task',
  'bot.turn.skipped': 'When a request is skipped or already answered',
  'dashboard.thread.updated': 'When you rename, archive or restore a chat',
  'api.message.received': 'From Chat or the API. Message text stays private.',
  'slack.message.received': 'Filter by channel, thread or mention',
}
const description = (t: Trigger) =>
  hints[t.event_type] ??
  (t.requires_connection ? 'Requires a connected bot' : t.scope === 'workspace' ? 'Admins only' : null)

type Props = { options: Trigger[]; value?: Trigger; choose: (trigger: Trigger) => void }
export const TriggerPicker = ({ options, value, choose }: Props) => {
  const [open, setOpen] = useState(false)
  const [query, setQuery] = useState('')
  const [group, setGroup] = useState('')
  const native = new Set(options.filter((t) => !t.scope).map(source))
  const sorted = options
    .slice()
    .sort(
      (a, b) =>
        Number(b.event_type === schedule) - Number(a.event_type === schedule) ||
        Number(native.has(source(b))) - Number(native.has(source(a))) ||
        source(a).localeCompare(source(b)) ||
        triggerTitle(a).localeCompare(triggerTitle(b)),
    )
  const terms = query.toLowerCase().trim().split(/\s+/)
  const matches = sorted.filter((t) => {
    const text = [source(t), triggerTitle(t), t.event_type, ...t.fields].join(' ').toLowerCase()
    return (!group || source(t) === group) && terms.every((term) => text.includes(term))
  })
  const pick = (t: Trigger) => {
    if (t.event_type !== value?.event_type) {
      choose(t)
    }
    setOpen(false)
  }
  return (
    <>
      <Button
        variant="outline"
        type="button"
        className="h-auto w-full justify-start gap-3 border-input text-left whitespace-normal wrap-anywhere [&_small]:block"
        aria-haspopup="dialog"
        onPointerEnter={() => void loadDialog()}
        onFocus={() => void loadDialog()}
        aria-label={'Trigger type: ' + (value ? triggerTitle(value) : 'Choose trigger')}
        onClick={() => {
          setOpen(true)
          setGroup('')
          setQuery('')
        }}
      >
        <span className="min-w-0">
          {value && value.event_type !== schedule && <small>{source(value)}</small>}
          {value ? triggerTitle(value) : 'Choose trigger'}
        </span>
        <ChevronDown size={16} className="ml-auto shrink-0 text-muted-foreground" />
      </Button>
      {open && (
        <Suspense
          fallback={
            <span className="sr-only" role="status">
              Opening triggers…
            </span>
          }
        >
          <Dialog title="Choose a trigger" onClose={() => setOpen(false)}>
            <div className="grid grid-cols-1 gap-2 border-b pb-3 min-[460px]:grid-cols-[minmax(0,1fr)_38%]">
              <SearchInput
                data-initial-focus
                aria-label="Search triggers"
                placeholder="Search triggers"
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === 'Enter' && matches[0] && !e.nativeEvent.isComposing) {
                    e.preventDefault()
                    pick(matches[0])
                  }
                }}
              />

              <SelectField
                value={group || 'all'}
                aria-label="Filter by source"
                onValueChange={(value) => setGroup(value === 'all' ? '' : value)}
              >
                <SelectItem value="all">All sources</SelectItem>
                {Array.from(new Set(sorted.map(source))).map((name) => (
                  <SelectItem key={name} value={name}>
                    {name}
                  </SelectItem>
                ))}
              </SelectField>
            </div>
            <div
              className="nowheel -mx-1 mt-2 h-[min(28rem,50dvh)] overflow-auto overscroll-contain p-1"
              key={group + query}
            >
              {!matches.length && (
                <p className="py-10 text-center text-sm text-muted-foreground">
                  No triggers found. Try another source or search.
                </p>
              )}
              {matches.map((t, i) => {
                const Icon = icon(t)
                const selected = t.event_type === value?.event_type
                const previous = matches[i - 1]
                return (
                  <div key={t.event_type}>
                    {t.event_type !== schedule && (!previous || source(previous) !== source(t)) && (
                      <h3 className="mx-3 mt-4 mb-1 text-xs font-semibold text-muted-foreground">
                        {source(t)}
                      </h3>
                    )}
                    <Button
                      variant="ghost"
                      type="button"
                      className="h-auto w-full justify-start gap-3 rounded-lg px-3 py-2.5 text-left whitespace-normal wrap-anywhere aria-pressed:bg-primary/10 aria-pressed:text-primary [&_small]:block"
                      aria-pressed={selected}
                      title={t.event_type}
                      onClick={() => pick(t)}
                    >
                      <span className="grid size-9 shrink-0 place-items-center rounded-lg bg-muted">
                        <Icon size={17} />
                      </span>
                      <span>
                        {triggerTitle(t)}
                        {description(t) && <small>{description(t)}</small>}
                      </span>
                      {selected && <Check className="text-primary ml-auto shrink-0" size={18} />}
                    </Button>
                  </div>
                )
              })}
            </div>
          </Dialog>
        </Suspense>
      )}
    </>
  )
}
