import { Cable } from 'lucide-react'
import { lazy } from 'react'
import type { DashboardExtension } from '@/extensions/types'
import { PageSkeleton } from '@/PageSkeleton'
const Connections = lazy(() => import('./Connections').then((m) => ({ default: m.Connections })))
export default {
  visible: (workspace) => workspace.user.admin,
  pages: [
    {
      key: 'connections',
      title: 'Connections',
      icon: Cable,
      order: 50,
      layout: 'split',
      component: ({ workspace, item, action }) => (
        <Connections workspace={workspace} plugin={item} name={action} />
      ),
      skeleton: (props) => <PageSkeleton page="connections" {...props} />,
    },
  ],
} satisfies DashboardExtension
