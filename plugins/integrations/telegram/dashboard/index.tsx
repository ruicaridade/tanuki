import { lazy } from 'react'
import { Send } from 'lucide-react'
import type { DashboardExtension } from '@/extensions/types'
import { PageSkeleton } from './PageSkeleton'

export default {
  pages: [
    {
      key: 'telegram',
      title: 'Telegram',
      order: 72,
      icon: Send,
      component: lazy(() => import('./Telegram').then((m) => ({ default: m.Telegram }))),
      skeleton: PageSkeleton,
    },
  ],
} satisfies DashboardExtension
