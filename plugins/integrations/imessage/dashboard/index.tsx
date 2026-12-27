import { MessageCircle } from 'lucide-react'
import { client } from '@/api'
import { lazyPage } from '@/extensions/lazyPage'
import type { DashboardExtension } from '@/extensions/types'
import { imessageQuery } from './api'

export default {
  channel: {
    title: 'iMessage',
    description: 'Each bot has its own number.',
    icon: MessageCircle,
    ...lazyPage(() => import('./Imessage').then((module) => module.Imessage)),
    prefetch: () => client.prefetchQuery(imessageQuery),
  },
} satisfies DashboardExtension
