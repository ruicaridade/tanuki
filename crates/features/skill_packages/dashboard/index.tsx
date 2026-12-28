import { lazyPage } from '@/extensions/lazyPage'
import type { DashboardExtension } from '@/extensions/types'
import { client } from '@/api'
import { libraryQuery } from './api'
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
      section: 'manage',
      ...lazyPage(() => import('./SystemSkills').then((module) => module.SystemSkills)),
      prefetch: () => client.prefetchQuery(libraryQuery),
      skeleton: PageSkeleton,
    },
  ],
} satisfies DashboardExtension
