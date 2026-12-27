import { Send } from 'lucide-react'
import { client } from '@/api'
import { lazyPage } from '@/extensions/lazyPage'
import type { DashboardExtension } from '@/extensions/types'
import { telegramQuery } from './api'

export default {
  channel: {
    title: 'Telegram',
    description: 'Link once for every bot.',
    icon: Send,
    ...lazyPage(() => import('./Telegram').then((module) => module.Telegram)),
    prefetch: () => client.prefetchQuery(telegramQuery),
  },
} satisfies DashboardExtension
