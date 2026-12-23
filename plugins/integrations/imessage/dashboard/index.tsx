import { lazy } from 'react'
import { MessageCircle } from 'lucide-react'
import type { DashboardExtension } from '@/extensions/types'

export default {
  channel: {
    title: 'iMessage',
    description: 'Each bot has its own number, so get one from every bot you want to text.',
    icon: MessageCircle,
    component: lazy(() => import('./Imessage').then((m) => ({ default: m.Imessage }))),
  },
} satisfies DashboardExtension
