import { lazy } from 'react'
import type { DashboardExtension } from '@/extensions/types'
import { PageSkeleton } from './PageSkeleton'
import { Button } from '@/components/ui/button'
import { href } from '@/navigation'
import { Activity } from 'lucide-react'
const load = () => import('./Activity').then((m) => ({ default: m.Activity }))

export default {
  pages: [
    {
      key: 'activity',
      title: 'Activity',
      icon: Activity,
      order: 40,
      layout: 'full',
      component: lazy(load),
      preload: load,
      skeleton: PageSkeleton,
    },
  ],
  contributions: {
    'workflows.run.actions': {
      component: ({ bot }) => (
        <a className="text-primary underline" href={href('activity', 'turns', bot.id)}>
          Follow in Activity
        </a>
      ),
    },
    'bots.profile.actions': {
      component: ({ bot }) => (
        <Button variant="ghost" size="sm" className="hidden @lg:inline-flex" asChild>
          <a href={href('activity', 'turns', bot.id)}>
            <Activity />
            Activity
          </a>
        </Button>
      ),
    },
  },
} satisfies DashboardExtension
