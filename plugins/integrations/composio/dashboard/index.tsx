import { lazy } from 'react'
import type { DashboardExtension } from '@/extensions/types'

export default {
  botTab: {
    title: 'Apps',
    visible: (bot) => bot.connections.includes('composio'),
    component: lazy(() => import('./AppsPanel').then((m) => ({ default: m.AppsPanel }))),
  },
} satisfies DashboardExtension
