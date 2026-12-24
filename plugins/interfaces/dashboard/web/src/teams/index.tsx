import { lazy } from 'react'
import { UsersRound } from 'lucide-react'
import type { DashboardExtension } from '@/extensions/types'
import { TeamsSkeleton } from './TeamsSkeleton'

export default {
  pages: [
    {
      key: 'teams',
      title: 'Teams',
      icon: UsersRound,
      order: 15,
      layout: 'split',
      component: lazy(() => import('./Teams').then((module) => ({ default: module.Teams }))),
      skeleton: TeamsSkeleton,
    },
  ],
} satisfies DashboardExtension
