import { cn } from '@/lib/utils'

import type { Layout } from './extensions/types'
export const titled = (layout: Layout = 'standard') => layout === 'standard' || layout === 'full'
export const mainLayout = (layout: Layout = 'standard') =>
  cn(
    '@container/main min-h-0 min-w-0 flex-1 overflow-auto outline-none',
    layout === 'standard' && '[scrollbar-gutter:stable]',
  )
export const pageLayout = (layout: Layout = 'standard') =>
  layout === 'canvas'
    ? 'flex h-full flex-col'
    : layout === 'standard'
      ? 'mx-auto w-full max-w-6xl px-4 py-6 md:px-8 md:py-8'
      : 'h-full'
export const shellLayout = 'flex h-dvh bg-sidebar'
export const sidebarLayout = 'flex w-61 shrink-0 flex-col bg-sidebar'
export const panelLayout =
  'flex min-w-0 flex-1 flex-col overflow-hidden bg-background md:my-2 md:mr-2 md:rounded-xl md:border md:shadow-panel'
export const headerLayout = (layout: Layout = 'standard') =>
  cn(
    '@container flex h-12 shrink-0 items-center gap-2 border-b pr-3 pl-2 md:h-11 md:pl-4',
    !titled(layout) && 'md:hidden',
  )
export const toolbarLayout =
  'flex min-h-11 shrink-0 flex-wrap items-center gap-2 border-b px-3 py-2 empty:hidden md:px-4'
export const sidebarItem =
  'group/nav flex h-7 min-w-0 items-center gap-2.5 rounded-lg px-2 text-sm font-medium text-muted-foreground transition-colors duration-100 hover:bg-sidebar-accent/60 hover:text-foreground aria-[current=page]:bg-sidebar-accent aria-[current=page]:text-foreground max-md:h-9 [&>img]:transition-transform [&>img]:duration-200 hover:[&>img]:scale-115 hover:[&>img]:-rotate-6 [&>svg]:size-4 [&>svg]:shrink-0'
