import { Bot } from 'lucide-react'
import { lazyPage } from '@/extensions/lazyPage'
import type { DashboardExtension } from '@/extensions/types'
import { ListPageSkeleton } from '@/PageSkeleton'
import { BotSkeleton } from './BotSkeleton'
import { client, profileQuery } from '../api'
import { list, panel } from './panels'

const bots = lazyPage(() => import('./Bots').then((module) => module.Bots))

export default {
  pages: [
    {
      key: 'bots',
      title: 'Bots',
      icon: Bot,
      order: 10,
      section: 'manage',
      layout: 'full',
      component: bots.component,
      preload: (route) =>
        Promise.all([
          bots.preload(),
          !route || !route.item ? list.preload() : undefined,
          !route || route.item ? panel.preload() : undefined,
        ]),
      prefetch: ({ item, action }) =>
        item && (!action || action === 'profile') ? client.prefetchQuery(profileQuery(item)) : undefined,
      skeleton: ({ item, action }) =>
        item ? <BotSkeleton action={action} /> : <ListPageSkeleton label="bots" />,
    },
  ],
} satisfies DashboardExtension
