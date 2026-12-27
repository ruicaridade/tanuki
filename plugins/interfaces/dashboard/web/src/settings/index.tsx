import { SlidersHorizontal } from 'lucide-react'
import { lazyPage } from '@/extensions/lazyPage'
import type { DashboardExtension } from '@/extensions/types'
import { client } from '../api'
import { settingsQuery } from './settings'
import { SettingsSkeleton } from './SettingsSkeleton'

const settings = lazyPage(() => import('./General').then((module) => module.General))

export default {
  visible: (workspace) => workspace.user.admin,
  pages: [
    {
      key: 'settings',
      title: 'General',
      icon: SlidersHorizontal,
      order: 75,
      section: 'manage',
      ...settings,
      prefetch: () => client.prefetchQuery(settingsQuery),
      skeleton: SettingsSkeleton,
    },
  ],
} satisfies DashboardExtension
