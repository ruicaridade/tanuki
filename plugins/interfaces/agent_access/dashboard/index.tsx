import { lazy } from 'react'
import { KeyRound } from 'lucide-react'
import type { DashboardExtension } from '@/extensions/types'
import { PageSkeleton } from './PageSkeleton'

export default {
  pages: [
    {
      key: 'agent-access',
      title: 'Agent access',
      order: 70,
      icon: KeyRound,
      component: lazy(() => import('./AgentAccess').then((m) => ({ default: m.AgentAccess }))),
      skeleton: PageSkeleton,
    },
  ],
} satisfies DashboardExtension
