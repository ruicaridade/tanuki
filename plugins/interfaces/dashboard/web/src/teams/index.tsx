import { lazy } from 'react'
import { UsersRound } from 'lucide-react'
import type { DashboardExtension } from '@/extensions/types'
import { TeamsSkeleton } from './TeamsSkeleton'

const load = () => import('./Teams').then((module) => ({ default: module.Teams }))

export default {
  pages: [
    {
      key: 'teams',
      title: 'Teams',
      icon: UsersRound,
      order: 15,
      layout: 'full',
      component: lazy(load),
      preload: load,
      skeleton: TeamsSkeleton,
    },
  ],
} satisfies DashboardExtension
