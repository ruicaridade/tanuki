import { lazy } from 'react'
import type { DashboardExtension } from '@/extensions/types'
import { PageSkeleton } from './PageSkeleton'
import { Button } from '@/components/ui/button'
import { href } from '@/navigation'
import { Activity } from 'lucide-react'
export default {
  pages: [
    {
      key: 'activity',
      title: 'Activity',
      icon: Activity,
      order: 40,
      component: lazy(() => import('./Activity').then((m) => ({ default: m.Activity }))),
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
        <Button variant="outline" className="hidden @lg:inline-flex" asChild>
          <a href={href('activity', 'turns', bot.id)}>
            <Activity />
            Activity
          </a>
        </Button>
      ),
    },
  },
} satisfies DashboardExtension
