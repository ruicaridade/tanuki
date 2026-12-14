import { Skeleton } from '@/components/ui/skeleton'
import { Loading } from '@/ui/Loading'

export const MessagesSkeleton = () => (
  <Loading label="messages" className="mx-auto grid max-w-3xl gap-2.5 py-7">
    <Skeleton className="mb-5 h-12 w-3/5 max-w-80 justify-self-end rounded-2xl rounded-br-md" />
    <div className="flex items-center gap-2">
      <Skeleton className="size-8 rounded-[28%]" />
      <Skeleton className="h-3.5 w-16" />
      <Skeleton className="h-3 w-24" />
    </div>
    <div className="grid gap-4 py-2 @lg:pl-10">
      <Skeleton className="h-3 w-full" />
      <Skeleton className="h-3 w-5/6" />
      <Skeleton className="h-3 w-1/2" />
    </div>
  </Loading>
)
