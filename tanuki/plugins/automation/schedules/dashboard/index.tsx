import { lazy } from 'react'
import type { DashboardExtension } from '@/extensions/types'
const Schedule = lazy(() => import('./Schedule').then((m) => ({ default: m.Schedule })))
export default {
  contributions: {
    'workflows.trigger.editor': {
      mode: 'replace',
      when: ({ trigger }) => trigger?.plugin === 'schedules' && !trigger.scope,
      component: ({ draft, update }) => (
        <Schedule runAt={draft.runAt} cron={draft.cron} zone={draft.zone} update={update} />
      ),
    },
  },
} satisfies DashboardExtension
