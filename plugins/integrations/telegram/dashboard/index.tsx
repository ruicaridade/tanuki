import { lazy } from 'react'
import { Send } from 'lucide-react'
import type { DashboardExtension } from '@/extensions/types'

export default {
  channel: {
    title: 'Telegram',
    description: 'Link your Telegram account once, and every bot here knows it’s you.',
    icon: Send,
    component: lazy(() => import('./Telegram').then((m) => ({ default: m.Telegram }))),
  },
} satisfies DashboardExtension
