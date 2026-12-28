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
    'slack.app.disconnected': {
      label: 'Slack app disconnected',
      trigger: 'Slack app disconnected',
      hint: 'When a bot couldn’t read Slack for five minutes',
    },
    'slack.app_deletion.failed': {
      label: 'Slack app not deleted',
      trigger: 'Slack app not deleted',
      hint: 'When Slack keeps an app that Tanuki tried to delete',
    },
  },
  title: 'Slack',
  icon: MessagesSquare,
}
