import type { ComponentType } from 'react'
import { Zap, type LucideIcon } from 'lucide-react'
import { label, type Bot, type Subscription, type Workflow } from './api'
import type { Draft } from './workflow'
export type TriggerProps = { bot?: Bot; draft: Draft; update: (changes: Partial<Draft>) => void }
declare module '@/extensions/types' {
  interface DashboardExtension {
    workflow?: {
      runAction?: ComponentType<{ bot: Bot }>
      trigger?: ComponentType<TriggerProps>
      matches?: (flow: Workflow, name: string) => boolean
    }
  }
}
type Rule = (
  subscription: Subscription,
) => { title: string; description: string; icon: LucideIcon } | undefined
const rules = import.meta.glob<Rule>('../../*/dashboard/systemRules.ts', {
  eager: true,
  import: 'default',
})
export const systemRule = (subscription: Subscription) => {
  const plugin = subscription.event_type.split('.')[0]
  return (
    rules['../../' + plugin + '/dashboard/systemRules.ts']?.(subscription) ?? {
      title: label(subscription.event_type),
      description: subscription.instruction,
      icon: Zap,
    }
  )
}
