import type { DashboardExtension } from '@tanuki/dashboard'
export { Level, botPath, editable, label, dateTime, usePages, request } from '@/api'
export { href, go } from '@/navigation'
export { Button } from '@/components/ui/button'
export { Input } from '@/components/ui/input'
export { CardSkeleton } from '@/ui/Loading'
export { Notice } from '@/ui/Notice'
export { PageActions, PageCrumb, PageToolbar } from '@/ui/PageHeader'
export { ExtensionSlot } from '@/extensions/ExtensionSlot'
export { useWorkspace } from '@/extensions/context'

export const defineExtension = (extension: DashboardExtension) => extension

type Compatible<Implementation extends typeof import('@tanuki/dashboard')> = Implementation
export type DashboardSDK = Compatible<typeof import('./index')>
