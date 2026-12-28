import { lazyPage } from '@/extensions/lazyPage'
import type { DashboardExtension } from '@/extensions/types'
import { client } from '@/api'
import { readFeed, turnsQuery } from './feed'
import { PageSkeleton } from './PageSkeleton'
import { Button } from '@/components/ui/button'
import { href, readRoute } from '@/navigation'
import { Activity } from 'lucide-react'

const prefetch = () => {
  const { page, query } = readFeed(readRoute())
  return page === 'turns' ? client.prefetchInfiniteQuery(turnsQuery(query)) : undefined
}

export default {
  pages: [
    {
      key: 'activity',
      title: 'Activity',
      icon: Activity,
      order: 40,
      layout: 'full',
      ...lazyPage(() => import('./Activity').then((module) => module.Activity)),
      prefetch,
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
