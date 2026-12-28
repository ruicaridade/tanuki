import { UsersRound } from 'lucide-react'
import { lazyPage } from '@/extensions/lazyPage'
import type { DashboardExtension } from '@/extensions/types'
import { client } from '../api'
import { teamPanel, teamThread } from './panels'
import { teamsQuery } from './teams'
import { TeamsSkeleton } from './TeamsSkeleton'

const teams = lazyPage(() => import('./Teams').then((module) => module.Teams))

export default {
  pages: [
    {
      key: 'teams',
      title: 'Teams',
      icon: UsersRound,
      order: 15,
      section: 'manage',
      layout: 'full',
      component: teams.component,
      preload: (route) =>
        Promise.all([
          teams.preload(),
          !route || (route.item && (!route.action || route.action === 'create'))
            ? teamPanel.preload()
            : undefined,
          !route || (route.action && route.action !== 'create') ? teamThread.preload() : undefined,
        ]),
      prefetch: () => client.prefetchQuery(teamsQuery),
      skeleton: TeamsSkeleton,
    },
  ],
} satisfies DashboardExtension
