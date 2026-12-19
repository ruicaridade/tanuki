import { cn } from '@/lib/utils'

import type { Layout } from './extensions/types'
export const mainLayout = (layout: Layout = 'standard') =>
  cn(
    'col-span-full row-start-2 min-w-0 overflow-auto outline-none',
    layout === 'standard' && '[scrollbar-gutter:stable]',
  )
export const pageLayout = (layout: Layout = 'standard') =>
  layout === 'canvas'
    ? 'flex h-full flex-col'
    : layout === 'split'
      ? 'h-full'
      : 'mx-auto w-full max-w-6xl px-4 py-7 md:px-8 md:py-10 lg:py-12'
export const shellLayout =
  'grid h-dvh grid-cols-[auto_minmax(0,1fr)_auto] grid-rows-[3.5rem_minmax(0,1fr)_auto] md:grid-rows-[4rem_minmax(0,1fr)]'
export const brandLayout =
  'flex items-center gap-2 border-b bg-card pl-4 pr-6 text-xl font-bold tracking-[-0.045em] md:px-6 lg:pr-10'
