import { Skeleton } from '@/components/ui/skeleton'
import { cn } from '@/lib/utils'
import { Loading } from '@/ui/Loading'
import {
  chevronLayout,
  feedLayout,
  filtersLayout,
  identityLayout,
  rowLayout,
  statsLayout,
  timeLayout,
} from './layout'

export const FeedSkeleton = ({ events }: { events: boolean }) => (
  <div className={feedLayout}>
    {!events && <div className={filtersLayout} />}
    <Loading label={events ? 'events' : 'turns'} count={8}>
      <div className="@container">
        <div className={rowLayout}>
          <Skeleton className="size-6 rounded-md" />
          <div className={identityLayout}>
            <Skeleton className="h-3 w-20" />
            <Skeleton className="h-3 w-1/3" />
          </div>
          {!events && (
            <div className={statsLayout}>
              <Skeleton className="h-3 w-9" />
              <Skeleton className="h-3 w-18" />
              <Skeleton className="hidden h-3 w-14 @3xl:block" />
              <Skeleton className="h-3 w-10 @3xl:justify-self-end" />
            </div>
          )}
          <Skeleton className={cn(timeLayout, 'h-3 w-20')} />
          <Skeleton className={cn(chevronLayout, 'size-3')} />
        </div>
      </div>
    </Loading>
  </div>
)
