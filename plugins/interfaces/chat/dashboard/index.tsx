import { lazyPage } from '@/extensions/lazyPage'
import type { DashboardExtension } from '@/extensions/types'
import { conversation, teamConversation } from './conversations'
import { PageSkeleton } from './PageSkeleton'
import { teamOf } from './teamItem'
import { Button } from '@/components/ui/button'
import { href } from '@/navigation'
import { MessagesSquare, MessageSquarePlus } from 'lucide-react'

const chat = lazyPage(() => import('./Chat').then((module) => module.Chat))

export default {
  pages: [
    {
      key: 'chat',
      title: 'Chat',
      icon: MessagesSquare,
      order: 20,
      layout: 'split',
      preload: (route) =>
        Promise.all([
          chat.preload(),
          !route || (route.item && route.action !== 'select') ? conversation.preload() : undefined,
          !route || teamOf(route.item) ? teamConversation.preload() : undefined,
        ]),
      component: ({ workspace, item, action }) => (
        <chat.component workspace={workspace} name={item} threadId={action} />
      ),
      skeleton: PageSkeleton,
      alias: (page, { action }) => page === 'bots' && action === 'chat',
    },
  ],
  commands: (workspace) => [
    {
      group: 'New thread',
      items: workspace.bots.map((bot) => ({
        title: 'Chat with ' + bot.display_name,
        icon: MessageSquarePlus,
        path: ['chat', bot.name],
      })),
    },
  ],
  contributions: {
    'bots.profile.actions': {
      component: ({ bot }) => (
        <Button size="sm" asChild>
          <a href={href('chat', bot.name)}>
            <MessageSquarePlus />
            Chat
          </a>
        </Button>
      ),
    },
  },
} satisfies DashboardExtension
