import { lazy } from 'react'
import { MonitorCog } from 'lucide-react'
import type { DashboardExtension } from '@/extensions/types'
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
      component: lazy(() => import('./Fleet').then((m) => ({ default: m.Fleet }))),
      skeleton: PageSkeleton,
    },
  ],
} satisfies DashboardExtension
