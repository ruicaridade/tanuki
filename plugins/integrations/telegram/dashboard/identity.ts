import { Send } from 'lucide-react'
export default {
  events: {
    'telegram.message.received': {
      label: 'Telegram message',
      trigger: 'New Telegram message',
      hint: 'Filter by chat or sender',
    },
    'telegram.bot.refused': {
      label: 'Telegram bot not connected',
      trigger: 'Telegram bot not connected',
      hint: 'When a bot can’t receive Telegram messages',
    },
  },
  title: 'Telegram',
  icon: Send,
}
