import type { LucideIcon } from 'lucide-react'
type Identity = {
  title: string
  icon?: LucideIcon
  events?: Record<string, { label?: string; trigger?: string; hint?: string }>
}
const modules = import.meta.glob<Identity>(
  [
    '../../../../*/dashboard/identity.ts',
    '../../../../*/dashboard/*/identity.ts',
    '../../../../../../plugins/*/*/dashboard/identity.ts',
  ],
  { eager: true, import: 'default' },
)
export const identities: Record<string, Identity> = Object.fromEntries(
  Object.entries(modules).map(([path, identity]) => [
    path
      .split('/')
      .filter((part) => part !== 'dashboard')
      .at(-2),
    identity,
  ]),
)

export const eventLabels = Object.fromEntries(
  Object.values(identities).flatMap((identity) => Object.entries(identity.events ?? {})),
)
