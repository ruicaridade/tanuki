import { Skeleton } from '@/components/ui/skeleton'
import { ActivityHeading } from './ActivityHeading'
import { UsageSkeleton } from './UsageSkeleton'
import { activityFilters, botFilter, periodFilter, turnSearch } from './layout'
import { FeedSkeleton } from './FeedSkeleton'
export const PageSkeleton = ({ item }: { item?: string }) => {
  return (
    <>
      <ActivityHeading>
        <Skeleton className="h-8 w-24" />
      </ActivityHeading>
      <div className="flex h-11 items-center gap-6 border-b px-1">
        <Skeleton className="h-4 w-15" />
        <Skeleton className="h-4 w-16" />
        <Skeleton className="h-4 w-16" />
      </div>
      <div className={activityFilters + ' my-5'}>
        {item !== 'usage' && (
          <Skeleton className={'h-9 min-w-0 flex-1 ' + (item === 'events' ? 'max-w-sm' : turnSearch)} />
        )}
        <Skeleton className={'h-9 ' + (item === 'events' ? 'w-32 sm:w-52' : botFilter)} />
        {item !== 'events' && <Skeleton className={'h-9 ' + periodFilter} />}
      </div>
      {item === 'usage' ? <UsageSkeleton /> : <FeedSkeleton events={item === 'events'} />}
    </>
  )
}
