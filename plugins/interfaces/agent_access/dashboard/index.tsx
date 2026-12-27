import { KeyRound } from 'lucide-react'
import { lazyPage } from '@/extensions/lazyPage'
import type { DashboardExtension } from '@/extensions/types'
import { client } from '@/api'
import { tokensQuery } from './api'
import { PageSkeleton } from './PageSkeleton'

export default {
  pages: [
    {
      key: 'agent-access',
      title: 'Agent access',
      order: 70,
      icon: KeyRound,
      section: 'manage',
      ...lazyPage(() => import('./AgentAccess').then((module) => module.AgentAccess)),
      prefetch: () => client.prefetchQuery(tokensQuery),
      skeleton: PageSkeleton,
    },
  ],
} satisfies DashboardExtension
