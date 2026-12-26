import { lazy } from 'react'
import type { DashboardExtension } from '@/extensions/types'
import { PageSkeleton } from './PageSkeleton'
import { Button } from '@/components/ui/button'
import { href } from '@/navigation'
import { MessagesSquare, MessageSquarePlus } from 'lucide-react'

const load = () => import('./Chat').then((m) => ({ default: m.Chat }))
const Chat = lazy(load)

export default {
  pages: [
    {
      key: 'chat',
      title: 'Chat',
      icon: MessagesSquare,
      order: 20,
      layout: 'split',
      preload: load,
      component: ({ workspace, item, action }) => (
        <Chat workspace={workspace} name={item} threadId={action} />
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
