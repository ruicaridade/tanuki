import { Bot } from 'lucide-react'
import type { DashboardExtension } from '@/extensions/types'
import { PageSkeleton } from '@/PageSkeleton'
import { Bots } from './Bots'
export default {
  pages: [
    {
      key: 'bots',
      title: 'Bots',
      icon: Bot,
      order: 10,
      layout: 'split',
      component: Bots,
      skeleton: (props) => <PageSkeleton page="bots" {...props} />,
    },
  ],
} satisfies DashboardExtension
