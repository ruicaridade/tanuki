import { MessagesSquare } from 'lucide-react'
export default {
  events: {
    'slack.message.received': {
      label: 'Slack message',
      trigger: 'New Slack message',
      hint: 'Filter by channel, thread or mention',
    },
  },
  title: 'Slack',
  icon: MessagesSquare,
}
