import { Fragment, type ReactNode } from 'react'
import { Skeleton } from '@/components/ui/skeleton'
import { cn } from '@/lib/utils'

type Props = {
  label: string
  className?: string
  count?: number
  children: ReactNode
}

export const Loading = ({ label, className, count = 1, children }: Props) => (
  <div role="status" className={className}>
    <span className="sr-only">Loading {label}…</span>
    {Array.from({ length: count }, (_, index) => (
      <Fragment key={index}>{children}</Fragment>
    ))}
  </div>
)

export const ListSkeleton = ({
  label,
  count = 3,
  avatarClassName,
}: Pick<Props, 'label' | 'count'> & { avatarClassName?: string }) => (
  <Loading label={label} count={count} className="grid gap-1">
    <div className="flex items-center gap-3 rounded-xl border border-transparent p-3">
      <Skeleton className={cn('size-10 rounded-xl', avatarClassName)} />
      <div className="grid flex-1 gap-2">
        <Skeleton className="h-3.5 w-3/5 max-w-44" />
        <Skeleton className="h-3 w-4/5 max-w-64" />
      </div>
    </div>
  </Loading>
)

export const CardSkeleton = ({ label, count = 2 }: Pick<Props, 'label' | 'count'>) => (
  <Loading label={label} count={count} className="grid gap-4">
    <div className="grid gap-3 rounded-xl border bg-card p-4">
      <Skeleton className="h-5 w-2/5 max-w-48" />
      <Skeleton className="h-3.5 w-full" />
      <Skeleton className="h-3.5 w-2/3" />
    </div>
  </Loading>
)
