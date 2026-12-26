import type { ComponentProps, ReactNode } from 'react'
import { Skeleton } from '@/components/ui/skeleton'
import { cn } from '@/lib/utils'
import { Loading } from './Loading'

export const rowLayout = 'flex min-h-11 min-w-0 items-center gap-3 px-4 text-sm md:px-5'

export const Row = ({ className, ...props }: ComponentProps<'a'>) => (
  <a
    className={cn(
      rowLayout,
      'group/row transition-colors duration-75 hover:bg-muted/70 focus-visible:-outline-offset-2',
      className,
    )}
    {...props}
  />
)

type GroupProps = {
  icon?: ReactNode
  title: string
  count?: ReactNode
  action?: ReactNode
  children: ReactNode
}

export const RowGroup = ({ icon, title, count, action, children }: GroupProps) => (
  <section aria-label={title} className="px-1 pt-1 md:px-2 md:pt-2">
    <header className="sticky top-0 z-10 flex h-9 items-center gap-2 rounded-lg bg-muted px-3 text-sm">
      {icon}
      <h2 className="font-medium">{title}</h2>
      {count !== undefined && <span className="text-muted-foreground tabular-nums">{count}</span>}
      {action && <div className="ml-auto flex items-center gap-1">{action}</div>}
    </header>
    <div className="[&>*]:rounded-lg [&>*]:px-3">{children}</div>
  </section>
)

export const RowMeta = ({ className, ...props }: ComponentProps<'span'>) => (
  <span
    className={cn('shrink-0 text-xs whitespace-nowrap text-muted-foreground tabular-nums', className)}
    {...props}
  />
)

export const RowsSkeleton = ({ label, count = 6 }: { label: string; count?: number }) => (
  <div className="px-1 pt-1 md:px-2 md:pt-2">
    <Skeleton className="h-9 rounded-lg bg-muted" />
    <Loading label={label} count={count}>
      <div className="flex h-11 items-center gap-3 px-3">
        <Skeleton className="size-6 rounded-md" />
        <Skeleton className="h-3 w-28" />
        <Skeleton className="h-3 w-1/3 max-sm:hidden" />
        <Skeleton className="ml-auto h-3 w-16" />
      </div>
    </Loading>
  </div>
)
