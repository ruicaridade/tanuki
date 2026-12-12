import { type ComponentProps, type ReactNode } from 'react'
import { cn } from '@/lib/utils'
export const SplitView = ({ showDetail, children }: { showDetail: boolean; children: ReactNode }) => (
  <div
    data-detail={showDetail ? 'active' : 'hidden'}
    className="group/split grid h-full grid-cols-1 grid-rows-1 min-[900px]:grid-cols-[clamp(16rem,22vw,20rem)_minmax(0,1fr)]"
  >
    {children}
  </div>
)
export const Directory = (props: ComponentProps<'section'>) => (
  <section
    className="flex min-w-0 flex-col border-sidebar-border bg-sidebar/50 max-[900px]:group-data-[detail=active]/split:hidden min-[900px]:border-r"
    {...props}
  />
)
export const DirectoryHeader = (props: ComponentProps<'div'>) => (
  <div className="grid gap-4 p-4 md:pt-6 [&_h1]:text-lg" {...props} />
)
export const DirectoryList = (props: ComponentProps<'div'>) => (
  <div className="min-h-0 space-y-1 overflow-y-auto overscroll-contain px-2.5 pb-5" {...props} />
)
export const DirectoryItem = ({ className, ...props }: ComponentProps<'a'>) => (
  <a
    className={cn(
      'group/item flex items-center gap-3 rounded-lg border border-transparent p-3 transition-colors hover:bg-muted aria-[current=page]:border-primary/20 aria-[current=page]:bg-primary/10 [&_small]:block [&_small]:truncate [&_strong]:block [&_strong]:truncate [&_strong]:font-medium',
      className,
    )}
    {...props}
  />
)
export const Detail = ({ className, ...props }: ComponentProps<'section'>) => (
  <section
    className={cn(
      '@container min-h-0 min-w-0 overflow-auto max-[900px]:group-data-[detail=hidden]/split:hidden',
      className,
    )}
    {...props}
  />
)
export const DirectoryBack = ({ className, ...props }: ComponentProps<'a'>) => (
  <a
    className={cn(
      'mb-5 inline-flex items-center gap-1.5 text-sm text-muted-foreground hover:text-foreground min-[900px]:hidden',
      className,
    )}
    {...props}
  />
)
