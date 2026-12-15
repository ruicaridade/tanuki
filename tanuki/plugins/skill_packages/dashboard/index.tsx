import { lazy } from 'react'
import type { DashboardExtension } from '@/extensions/types'
import { PageSkeleton } from './PageSkeleton'
import { BookOpen } from 'lucide-react'
export default {
  visible: (workspace) => workspace.user.admin,
  pages: [
    {
      key: 'skills',
      title: 'Skills',
      order: 60,
      icon: BookOpen,
      component: lazy(() => import('./SystemSkills').then((m) => ({ default: m.SystemSkills }))),
      skeleton: PageSkeleton,
    },
  ],
} satisfies DashboardExtension
