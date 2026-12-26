import { type ComponentProps, type ReactNode } from 'react'
import { cn } from '@/lib/utils'
export const SplitView = ({ showDetail, children }: { showDetail: boolean; children: ReactNode }) => (
  <div
    data-detail={showDetail ? 'active' : 'hidden'}
    className="group/split grid h-full grid-cols-1 grid-rows-1 min-[900px]:grid-cols-[clamp(16.5rem,24vw,21rem)_minmax(0,1fr)]"
  >
    {children}
  </div>
)
export const Directory = (props: ComponentProps<'section'>) => (
  <section
    className="flex min-w-0 flex-col max-[900px]:group-data-[detail=active]/split:hidden min-[900px]:border-r"
    {...props}
  />
)
export const DirectoryHeader = (props: ComponentProps<'div'>) => (
  <div className="grid gap-2 px-2 pt-2 pb-1.5 md:[&>:first-child]:pl-2" {...props} />
)
export const DirectoryList = (props: ComponentProps<'div'>) => (
  <div className="min-h-0 space-y-px overflow-y-auto overscroll-contain px-2 pt-1 pb-4" {...props} />
)
export const Detail = ({ className, ...props }: ComponentProps<'section'>) => (
  <section
    className={cn(
      '@container relative min-h-0 min-w-0 overflow-auto max-[900px]:group-data-[detail=hidden]/split:hidden',
      className,
    )}
    {...props}
  />
)
export const DirectoryBack = ({ className, ...props }: ComponentProps<'a'>) => (
  <a
    className={cn(
      'mb-4 inline-flex items-center gap-1.5 text-sm text-muted-foreground hover:text-foreground min-[900px]:hidden',
      className,
    )}
    {...props}
  />
)
