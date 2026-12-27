import { lazy } from 'react'
import { MessageCircle } from 'lucide-react'
import type { DashboardExtension } from '@/extensions/types'

export default {
  channel: {
    title: 'iMessage',
    description: 'Each bot has its own number.',
    icon: MessageCircle,
    component: lazy(() => import('./Imessage').then((m) => ({ default: m.Imessage }))),
  },
} satisfies DashboardExtension
