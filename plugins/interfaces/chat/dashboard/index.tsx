import { lazyPage } from '@/extensions/lazyPage'
import type { DashboardExtension } from '@/extensions/types'
import { client } from '@/api'
import { Button } from '@/components/ui/button'
import { href } from '@/navigation'
import { teamsQuery } from '@/teams/teams'
import { MessageCircle } from 'lucide-react'
import { PageSkeleton } from './PageSkeleton'
import { teamItem, teamOf } from './teamItem'

const chat = lazyPage(() => import('./Chat').then((module) => module.Chat))

export default {
  pages: [
    {
      key: 'chat',
      title: 'Bots',
      icon: MessageCircle,
      layout: 'full',
      conversations: {
        bot: (name) => ['chat', name],
        team: (name) => ['chat', teamItem(name)],
      },
      preload: chat.preload,
      prefetch: ({ item }) => (teamOf(item) ? client.prefetchQuery(teamsQuery) : undefined),
      component: ({ workspace, item, action }) => (
        <chat.component workspace={workspace} name={item} threadId={action} />
      ),
      skeleton: PageSkeleton,
      alias: (page, { action }) => page === 'bots' && action === 'chat',
    },
  ],
  contributions: {
    'bots.profile.actions': {
      component: ({ bot }) => (
        <Button size="sm" asChild>
          <a href={href('chat', bot.name)}>
            <MessageCircle />
            Message
          </a>
        </Button>
      ),
    },
  },
} satisfies DashboardExtension
