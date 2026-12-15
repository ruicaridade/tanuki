import { Skeleton } from '@/components/ui/skeleton'
import { MessagesSkeleton } from './MessagesSkeleton'
import { Loading } from '@/ui/Loading'
import { SplitSkeleton } from '@/PageSkeleton'
export const PageSkeleton = ({ item, action }: { item?: string; action?: string }) => (
  <SplitSkeleton item={item} label="threads" filter avatarClassName="size-9.5 rounded-[28%]" fullHeight>
    {!item || action === 'select' ? (
      <div className="mx-auto grid max-w-[56rem] gap-6 px-5 py-4 @lg:px-10 @lg:py-12 @3xl:py-18">
        <Skeleton className="h-16 w-1/2" />
        <Loading
          label="available bots"
          count={3}
          className="grid gap-3 @sm:grid-cols-2 @2xl:grid-cols-3 @lg:gap-4"
        >
          <Skeleton className="h-24 rounded-2xl @sm:h-48" />
        </Loading>
      </div>
    ) : (
      <div className="flex h-full flex-col">
        <div className="flex items-center gap-2 border-b bg-card p-3 @lg:gap-3 @lg:px-7 @lg:py-5">
          <Skeleton className="size-4.5 min-[900px]:hidden" />
          <Skeleton className="size-9.5 rounded-[28%]" />
          <div className="grid h-10 flex-1 content-center gap-2">
            <Skeleton className="h-4 w-3/5 max-w-48" />
            <Skeleton className="h-3 w-1/2 max-w-28" />
          </div>
        </div>
        <div className="min-h-0 flex-1 overflow-hidden px-4 @lg:px-8">
          <MessagesSkeleton />
        </div>
        <div className="px-4 pt-4 pb-[max(1rem,env(safe-area-inset-bottom))] @lg:px-8 @lg:pb-8">
          <Skeleton className="mx-auto h-28.5 max-w-3xl rounded-2xl @lg:h-30.5" />
        </div>
      </div>
    )}
  </SplitSkeleton>
)
