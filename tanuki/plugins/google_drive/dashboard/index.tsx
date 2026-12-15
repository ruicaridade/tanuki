import { lazy } from 'react'
import type { DashboardExtension } from '@/extensions/types'
export default {
  contributions: {
    'workflows.trigger.editor': {
      mode: 'replace',
      when: ({ trigger }) => trigger?.plugin === 'google_drive' && !trigger.scope,
      component: lazy(() => import('./DriveTarget').then((m) => ({ default: m.DriveTarget }))),
    },
  },
  fields: {
    credentials: lazy(() => import('./Connection').then((m) => ({ default: m.DriveKey }))),
    settings: lazy(() => import('./Connection').then((m) => ({ default: m.Settings }))),
    summary: lazy(() => import('./Connection').then((m) => ({ default: m.Summary }))),
    hint: ({ settings }) =>
      settings.all_drives !== true && !String(settings.drives ?? '').trim() ? (
        <p className="text-sm text-muted-foreground">
          Choose at least one shared drive or explicitly allow all drives to give this bot access.
        </p>
      ) : null,
  },
} satisfies DashboardExtension
