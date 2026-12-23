import { MessagesSquare } from 'lucide-react'
export default {
  events: {
    'slack.message.received': {
      label: 'Slack message',
      trigger: 'New Slack message',
      hint: 'Filter by channel, thread or mention',
    },
    'slack.message.failed': {
      label: 'Slack message not delivered',
      trigger: 'Slack message not delivered',
      hint: 'When a bot’s message to another conversation can’t be delivered',
    },
  },
  title: 'Slack',
  icon: MessagesSquare,
}
