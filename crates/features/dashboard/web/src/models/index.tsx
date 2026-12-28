import { Brain } from 'lucide-react'
import { lazyPage } from '@/extensions/lazyPage'
import type { DashboardExtension } from '@/extensions/types'
import { ListPageSkeleton } from '@/PageSkeleton'
import { client } from '../api'
import { modelsQuery, providersQuery } from './models'

const models = lazyPage(() => import('./Models').then((module) => module.Models))

export default {
  visible: (workspace) => workspace.user.admin,
  pages: [
    {
      key: 'models',
      title: 'Models',
      icon: Brain,
      order: 45,
      section: 'manage',
      layout: 'full',
      ...models,
      prefetch: () =>
        Promise.all([client.prefetchQuery(modelsQuery), client.prefetchQuery(providersQuery)]),
      skeleton: () => <ListPageSkeleton label="models" />,
    },
  ],
} satisfies DashboardExtension
