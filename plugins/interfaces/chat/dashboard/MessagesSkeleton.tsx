import { Skeleton } from '@/components/ui/skeleton'
import { Loading } from '@/ui/Loading'

export const MessagesSkeleton = () => (
  <Loading label="messages" count={2} className="mx-auto max-w-[44rem]">
    <div className="mt-5 grid gap-5">
      <Skeleton className="ml-auto h-10 w-2/5 rounded-[1.25rem]" />
      <div className="flex items-end gap-2">
        <Skeleton className="size-7 rounded-full" />
        <Skeleton className="h-20 w-3/5 rounded-[1.25rem]" />
      </div>
    </div>
  </Loading>
)
