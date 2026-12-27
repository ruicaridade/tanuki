import { Cable } from 'lucide-react'
import { lazyPage } from '@/extensions/lazyPage'
import type { DashboardExtension } from '@/extensions/types'
import { prefetchConnections } from './api'
import { connectionForm, connectionSettings } from './panels'
import { ConnectionPageSkeleton } from './ConnectionSkeleton'

const connections = lazyPage(() => import('./Connections').then((module) => module.Connections))

export default {
  visible: (workspace) => workspace.user.admin,
  pages: [
    {
      key: 'connections',
      title: 'Connections',
      icon: Cable,
      order: 50,
      section: 'manage',
      layout: 'full',
      preload: (route) =>
        Promise.all([
          connections.preload(),
          !route || (route.item === 'new' && route.action) ? connectionForm.preload() : undefined,
          !route || (route.item && route.item !== 'new') ? connectionSettings.preload() : undefined,
        ]),
      prefetch: prefetchConnections,
      component: ({ workspace, item, action }) => (
        <connections.component workspace={workspace} plugin={item} name={action} />
      ),
      skeleton: ConnectionPageSkeleton,
    },
  ],
} satisfies DashboardExtension
