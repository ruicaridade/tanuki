import { MessageCircle } from 'lucide-react'
export default {
  events: {
    'imessage.message.received': {
      label: 'iMessage',
      trigger: 'New iMessage',
      hint: 'Filter by sender',
    },
    'imessage.bot.refused': {
      label: 'iMessage not connected',
      trigger: 'iMessage not connected',
      hint: 'When Photon refuses a bot’s key or address',
    },
  },
  title: 'iMessage',
  icon: MessageCircle,
}
