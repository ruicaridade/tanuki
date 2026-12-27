import { House } from 'lucide-react'
import { client } from '../api'
import { approvalsQuery } from '../approvals'
import { lazyPage } from '../extensions/lazyPage'
import type { DashboardExtension } from '../extensions/types'
import { RowsSkeleton } from '../ui/Rows'
import { ApprovalCount } from './ApprovalCount'
import { statusesQuery } from './statuses'

export default {
  pages: [
    {
      key: 'home',
      title: 'Home',
      icon: House,
      order: 0,
      layout: 'full',
      ...lazyPage(() => import('./Home').then((module) => module.Home)),
      prefetch: () =>
        Promise.all([client.prefetchQuery(approvalsQuery), client.prefetchQuery(statusesQuery)]),
      skeleton: () => <RowsSkeleton label="what needs you" count={3} />,
      badge: ApprovalCount,
    },
  ],
} satisfies DashboardExtension
