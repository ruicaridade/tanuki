import { lazy } from 'react'
import type { DashboardExtension } from '@/extensions/types'
const Schedule = lazy(() => import('./Schedule').then((m) => ({ default: m.Schedule })))
export default {
  workflow: {
    trigger: ({ draft, update }) => <Schedule cron={draft.cron} zone={draft.zone} update={update} />,
  },
} satisfies DashboardExtension
