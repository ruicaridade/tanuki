import { Skeleton } from '@/components/ui/skeleton'
import { ListPageSkeleton } from '@/PageSkeleton'
import { Loading } from '@/ui/Loading'

export const connectionLayout =
  '@container mx-auto grid max-w-3xl min-w-0 grid-cols-1 gap-6 px-4 py-6 md:px-8 md:py-8'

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
    <div className="flex items-center gap-1">
      <Skeleton className="h-7 w-22 rounded-full" />
      <Skeleton className="h-7 w-18 rounded-full" />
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

export const ConnectionPageSkeleton = ({ item }: { item?: string }) =>
  item ? (
    <div className={connectionLayout}>
      <ConnectionSkeleton />
    </div>
  ) : (
    <ListPageSkeleton label="connections" />
  )
