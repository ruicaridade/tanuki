import { lazy } from 'react'
import { MonitorCog } from 'lucide-react'
import type { DashboardExtension } from '@/extensions/types'
import { PageSkeleton } from './PageSkeleton'

const load = () => import('./Fleet').then((m) => ({ default: m.Fleet }))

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
      component: lazy(load),
      preload: load,
      skeleton: PageSkeleton,
    },
  ],
} satisfies DashboardExtension
