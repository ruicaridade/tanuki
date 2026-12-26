import { Skeleton } from '@/components/ui/skeleton'
import { MessagesSkeleton } from './MessagesSkeleton'
import { Loading } from '@/ui/Loading'
import { SplitSkeleton } from '@/PageSkeleton'
export const PageSkeleton = ({ item, action }: { item?: string; action?: string }) => (
  <SplitSkeleton item={item} label="threads" avatarClassName="size-5 rounded-[28%]">
    {!item || action === 'select' ? (
      <div className="mx-auto grid max-w-3xl gap-6 px-4 py-6 @lg:px-8 @lg:py-14">
        <Skeleton className="h-11 w-1/2" />
        <Loading label="available bots" count={5} className="grid divide-y rounded-xl border bg-card">
          <div className="flex h-15 items-center gap-3.5 px-4">
            <Skeleton className="size-8 rounded-[28%]" />
            <Skeleton className="h-3 w-1/2" />
          </div>
        </Loading>
      </div>
    ) : (
      <div className="flex h-full flex-col">
        <div className="flex h-11 items-center gap-2.5 border-b px-3 @lg:px-4">
          <Skeleton className="size-4.5 min-[900px]:hidden" />
          <Skeleton className="size-5 rounded-[28%]" />
          <Skeleton className="h-3.5 w-3/5 max-w-60" />
        </div>
        <div className="min-h-0 flex-1 overflow-hidden px-4 @lg:px-8">
          <MessagesSkeleton />
        </div>
        <div className="px-4 pt-4 pb-[max(1rem,env(safe-area-inset-bottom))] @lg:px-8 @lg:pb-6">
          <Skeleton className="mx-auto h-26 max-w-[44rem] rounded-2xl" />
        </div>
      </div>
    )}
  </SplitSkeleton>
)
