import { lazy } from 'react'
import { Send } from 'lucide-react'
import type { DashboardExtension } from '@/extensions/types'

export default {
  channel: {
    title: 'Telegram',
    description: 'Link once for every bot.',
    icon: Send,
    component: lazy(() => import('./Telegram').then((m) => ({ default: m.Telegram }))),
  },
} satisfies DashboardExtension
