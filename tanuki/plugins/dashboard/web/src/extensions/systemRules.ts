import { AtSign, MessagesSquare, MessageSquareLock, Zap } from 'lucide-react'
import { label, type Subscription } from '../api'

export const systemRule = (subscription: Subscription) => {
  const { event_type: event, filter } = subscription
  if (event === 'slack.message.received') {
    const fields = new Set(filter.conditions.map((condition) => condition.field))
    if (fields.has('mentioned_user_ids')) {
      return {
        title: 'Mentions',
        description: 'When someone mentions the bot in Slack.',
        icon: AtSign,
      }
    }
    if (fields.has('direct_to_user_id')) {
      return {
        title: 'Direct messages',
        description: 'When a person sends the bot a direct message.',
        icon: MessageSquareLock,
      }
    }
    if (fields.has('is_thread_reply') && filter.in_conversation) {
      return {
        title: 'Thread replies',
        description: 'When a person replies in a thread the bot has already joined.',
        icon: MessagesSquare,
      }
    }
  }
  return { title: label(event), description: subscription.instruction, icon: Zap }
}
