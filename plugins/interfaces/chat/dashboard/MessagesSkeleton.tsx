import { Skeleton } from '@/components/ui/skeleton'
import { Loading } from '@/ui/Loading'

export const MessagesSkeleton = () => (
  <Loading label="messages" count={2} className="mx-auto max-w-[44rem]">
    <div className="my-5 grid grid-cols-[1.75rem_minmax(0,1fr)] gap-x-3">
      <Skeleton className="size-7 rounded-full" />
      <div className="grid gap-3 pt-2">
        <Skeleton className="h-3.5 w-24" />
        <Skeleton className="h-3 w-full" />
        <Skeleton className="h-3 w-3/5" />
      </div>
    </div>
  </Loading>
)
