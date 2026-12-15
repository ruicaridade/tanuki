import { Zap, type LucideIcon } from 'lucide-react'
import { label, type Subscription, type Workflow } from './api'
declare module '@tanuki/dashboard' {
  interface DashboardExtension {
    workflow?: { matches?: (flow: Workflow, name: string) => boolean }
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
