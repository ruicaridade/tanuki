import { Bot } from 'lucide-react'
import type { DashboardExtension } from '@/extensions/types'
import { ListPageSkeleton } from '@/PageSkeleton'
import { Bots, loadPanel } from './Bots'
import { BotSkeleton } from './BotSkeleton'

export default {
  pages: [
    {
      key: 'bots',
      title: 'Bots',
      icon: Bot,
      order: 10,
      layout: 'full',
      component: Bots,
      preload: loadPanel,
      skeleton: ({ item, action }) =>
        item ? <BotSkeleton action={action} /> : <ListPageSkeleton label="bots" />,
    },
  ],
} satisfies DashboardExtension
