import { Cable } from 'lucide-react'
import { lazy } from 'react'
import type { DashboardExtension } from '@/extensions/types'
import { ConnectionPageSkeleton } from './ConnectionSkeleton'

const load = () => import('./Connections').then((m) => ({ default: m.Connections }))
const Connections = lazy(load)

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
      preload: load,
      component: ({ workspace, item, action }) => (
        <Connections workspace={workspace} plugin={item} name={action} />
      ),
      skeleton: ConnectionPageSkeleton,
    },
  ],
} satisfies DashboardExtension
