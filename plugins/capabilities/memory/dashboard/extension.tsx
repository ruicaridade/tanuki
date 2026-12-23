import { lazy } from 'react'
import { defineExtension } from '@tanuki/dashboard'
export default defineExtension({
  botTab: {
    title: 'Memory',
    component: lazy(() => import('./MemoryPanel').then((m) => ({ default: m.MemoryPanel }))),
  },
})
