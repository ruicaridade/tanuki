import { lazy } from 'react'
import type { DashboardExtension } from '@/extensions/types'
import { PageSkeleton, isEditor } from './PageSkeleton'
import { Workflow, Plus } from 'lucide-react'
import { editable } from '@/api'
import { Inbox } from './Inbox'
const load = () => import('./Page')

export default {
  pages: [
    {
      key: 'workflows',
      title: 'Workflows',
      icon: Workflow,
      order: 30,
      layout: ({ item }) => (isEditor(item) ? 'canvas' : 'full'),
      component: lazy(load),
      preload: load,
      skeleton: PageSkeleton,
    },
  ],
  commands: (workspace) =>
    workspace.bots.some(editable)
      ? [
          {
            group: 'Workflows',
            items: [{ title: 'New workflow', icon: Plus, path: ['workflows', 'new'] }],
          },
        ]
      : [],
  contributions: {
    'dashboard.header': { component: Inbox },
    'connections.panels': { component: lazy(() => import('./Uses')) },
  },
} satisfies DashboardExtension
