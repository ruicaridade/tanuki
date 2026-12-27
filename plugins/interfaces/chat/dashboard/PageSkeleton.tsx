import { Skeleton } from '@/components/ui/skeleton'
import { MessagesSkeleton } from './MessagesSkeleton'

export const PageSkeleton = () => (
  <div className="@container flex h-full flex-col">
    <div className="min-h-0 flex-1 overflow-hidden px-4 @lg:px-8">
      <MessagesSkeleton />
    </div>
    <div className="px-4 pt-4 pb-[max(1rem,env(safe-area-inset-bottom))] @lg:px-8 @lg:pb-6">
      <Skeleton className="mx-auto h-13 max-w-[44rem] rounded-[1.625rem]" />
    </div>
  </div>
)
