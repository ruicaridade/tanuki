import { lazy } from 'react'
import type { DashboardExtension } from '@/extensions/types'
import { PageSkeleton } from './PageSkeleton'
import { BookOpen } from 'lucide-react'
const load = () => import('./SystemSkills').then((m) => ({ default: m.SystemSkills }))

export default {
  visible: (workspace) => workspace.user.admin,
  pages: [
    {
      key: 'skills',
      title: 'Skills',
      order: 60,
      icon: BookOpen,
      section: 'manage',
      component: lazy(load),
      preload: load,
      skeleton: PageSkeleton,
    },
  ],
} satisfies DashboardExtension
