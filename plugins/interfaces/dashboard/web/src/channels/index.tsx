import { lazy } from 'react'
import { RadioTower } from 'lucide-react'
import { channelsFor } from '@/extensions/registry'
import type { DashboardExtension } from '@/extensions/types'
import { PageSkeleton } from './PageSkeleton'

export default {
  pages: [
    {
      key: 'channels',
      title: 'Channels',
      order: 55,
      icon: RadioTower,
      visible: (workspace) => channelsFor(workspace).length > 0,
      component: lazy(() => import('./Channels').then((m) => ({ default: m.Channels }))),
      skeleton: PageSkeleton,
    },
  ],
} satisfies DashboardExtension
