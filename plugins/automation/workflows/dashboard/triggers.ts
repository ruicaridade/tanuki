import { eventLabels } from '@/extensions/identities'
import { label, type Workspace } from './api'

export type Trigger = Workspace['triggers'][number]
const titles: Record<string, string> = {
  'bot.updated': 'Bot profile updated',
  'bot.created': 'Bot created',
  'bot.deleted': 'Bot deleted',
  'api.message.received': 'Message sent by me',
  'tanuki.started': 'Tanuki started',
}
export const triggerTitle = (t: Trigger) =>
  eventLabels[t.event_type]?.trigger ??
  titles[t.event_type] ??
  label(
    ['user', 'connection'].includes(t.plugin)
      ? t.event_type
      : t.event_type.split('.').slice(1).join('.') || t.event_type,
  )
