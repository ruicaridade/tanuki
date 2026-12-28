import { HeartPulse } from 'lucide-react'
import { lazyPage } from '@/extensions/lazyPage'
import type { DashboardExtension } from '@/extensions/types'
import { client } from '../api'
import { SettingsSkeleton } from '../settings/SettingsSkeleton'
import { systemQuery } from './system'

export default {
  visible: (workspace) => workspace.user.admin,
  pages: [
    {
      key: 'system',
      title: 'System',
      icon: HeartPulse,
      order: 80,
      section: 'manage',
      ...lazyPage(() => import('./System').then((module) => module.System)),
      prefetch: () => client.prefetchQuery(systemQuery),
      skeleton: SettingsSkeleton,
    },
  ],
} satisfies DashboardExtension
