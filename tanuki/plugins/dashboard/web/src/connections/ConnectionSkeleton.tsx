import { Skeleton } from '@/components/ui/skeleton'
import { Loading } from '@/ui/Loading'

export const connectionLayout = 'mx-auto grid max-w-3xl min-w-0 gap-6 px-5 py-6 @lg:px-10 @lg:py-10'

export const ConnectionSkeleton = () => (
  <div className="grid gap-6">
    <div className="flex items-center gap-4">
      <Skeleton className="size-10 rounded-xl" />
      <div className="grid min-w-0 flex-1 gap-2 py-1">
        <Skeleton className="h-4 w-3/4 max-w-32" />
        <Skeleton className="h-3 w-full max-w-60" />
      </div>
      <Skeleton className="h-8 w-28 @lg:w-36" />
    </div>
    <div className="flex h-11 items-center gap-6 border-b">
      <Skeleton className="h-3.5 w-20" />
      <Skeleton className="h-3.5 w-16" />
    </div>
    <div className="grid gap-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <Skeleton className="my-0.75 h-3.5 w-30" />
        <Skeleton className="h-9 w-40" />
      </div>
      <Loading label="bot access" className="grid gap-4" count={2}>
        <div className="flex items-center gap-3">
          <Skeleton className="size-9 rounded-[28%]" />
          <Skeleton className="h-3.5 w-1/3 max-w-32" />
          <Skeleton className="ml-auto h-8 w-22" />
        </div>
      </Loading>
    </div>
  </div>
)
