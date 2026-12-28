import { lazy } from 'react'
import { MonitorCog } from 'lucide-react'
import { lazyPage } from '@/extensions/lazyPage'
import type { DashboardExtension } from '@/extensions/types'
import { client } from '@/api'
import { fleetQuery } from './api'
import { PageSkeleton } from './PageSkeleton'

export default {
  botTab: {
    title: 'Computer',
    component: lazy(() => import('./ComputerPanel').then((m) => ({ default: m.ComputerPanel }))),
  },
  pages: [
    {
      key: 'computers',
      title: 'Computers',
      order: 65,
      icon: MonitorCog,
      visible: (workspace) => workspace.user.admin,
      section: 'manage',
      ...lazyPage(() => import('./Fleet').then((module) => module.Fleet)),
      prefetch: () => client.prefetchQuery(fleetQuery),
      skeleton: PageSkeleton,
    },
  ],
} satisfies DashboardExtension
