import { lazy } from 'react'
import type { DashboardExtension } from '@/extensions/types'
export default {
  botTab: {
    title: 'Memory',
    component: lazy(() => import('./MemoryPanel').then((m) => ({ default: m.MemoryPanel }))),
  },
} satisfies DashboardExtension
