import { lazy } from 'react'
import { lazyPage } from '@/extensions/lazyPage'
import type { DashboardExtension } from '@/extensions/types'
import { PageSkeleton, isEditor } from './PageSkeleton'
import { Workflow, Plus } from 'lucide-react'
import { editable } from '@/api'
import { prefetchWorkflows } from './api'
import { editor } from './editorPage'
import { Inbox } from './Inbox'

const page = lazyPage(() => import('./Page').then((module) => module.default))

export default {
  pages: [
    {
      key: 'workflows',
      title: 'Workflows',
      icon: Workflow,
      order: 30,
      layout: ({ item }) => (isEditor(item) ? 'canvas' : 'full'),
      component: page.component,
      preload: (route) =>
        Promise.all([page.preload(), !route || isEditor(route.item) ? editor.preload() : undefined]),
      prefetch: ({ item }) => prefetchWorkflows(item),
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
