import { lazy } from 'react'
import { KeyRound } from 'lucide-react'
import type { DashboardExtension } from '@/extensions/types'
import { PageSkeleton } from './PageSkeleton'

const load = () => import('./AgentAccess').then((m) => ({ default: m.AgentAccess }))

export default {
  pages: [
    {
      key: 'agent-access',
      title: 'Agent access',
      order: 70,
      icon: KeyRound,
      section: 'manage',
      component: lazy(load),
      preload: load,
      skeleton: PageSkeleton,
    },
  ],
} satisfies DashboardExtension
