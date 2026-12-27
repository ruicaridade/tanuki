import { RadioTower } from 'lucide-react'
import { channelsFor } from '@/extensions/registry'
import { lazyPage } from '@/extensions/lazyPage'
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
      section: 'manage',
      ...lazyPage(() => import('./Channels').then((module) => module.Channels)),
      prefetch: (_, workspace) => {
        for (const channel of channelsFor(workspace)) {
          void channel.preload?.().catch(() => undefined)
          channel.prefetch?.()
        }
      },
      skeleton: PageSkeleton,
    },
  ],
} satisfies DashboardExtension
