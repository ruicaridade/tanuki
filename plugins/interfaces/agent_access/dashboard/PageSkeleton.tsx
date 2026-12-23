import { Skeleton } from '@/components/ui/skeleton'
import { Loading } from '@/ui/Loading'

export const PageSkeleton = () => (
  <div className="mx-auto grid max-w-4xl grid-cols-1 gap-6">
    <div className="flex flex-wrap items-center justify-between gap-3">
      <Skeleton className="h-9 w-44" />
      <Skeleton className="h-9 w-32" />
    </div>
    <Skeleton className="h-6 w-full max-w-xl" />
    <Loading label="tokens" count={2} className="grid gap-3">
      <Skeleton className="h-18 rounded-xl" />
    </Loading>
  </div>
)
