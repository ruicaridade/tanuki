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
const modules = import.meta.glob<Rule>(
  ['../../*/dashboard/systemRules.ts', '../../../../plugins/*/*/dashboard/systemRules.ts'],
  { eager: true, import: 'default' },
)
const rules = Object.fromEntries(
  Object.entries(modules).map(([path, rule]) => [path.split('/').at(-3), rule]),
)
export const systemRule = (subscription: Subscription) => {
  const [plugin = ''] = subscription.event_type.split('.')
  return (
    rules[plugin]?.(subscription) ?? {
      title: label(subscription.event_type),
      description: subscription.instruction,
      icon: Zap,
    }
  )
}
