import { Card } from '@/components/ui/card'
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
  statusLayout,
  timeLayout,
} from './layout'

export const FeedSkeleton = ({ events }: { events: boolean }) => (
  <Card className={feedLayout}>
    {!events && (
      <div className={filtersLayout}>
        <Skeleton className="h-8 w-22" />
        <Skeleton className="mx-3 h-3.5 w-24" />
        <Skeleton className="ml-auto hidden h-5 w-20 sm:block" />
      </div>
    )}
    <Loading label={events ? 'events' : 'turns'} className="divide-y" count={6}>
      <div className="@container">
        <div className={rowLayout}>
          <Skeleton className="size-9 rounded-[28%]" />
          <div className={identityLayout} data-event-only={events}>
            <Skeleton className="my-0.75 h-3.5 w-3/4 max-w-24" />
            <Skeleton className="my-0.5 h-3 w-5/6 max-w-36" />
          </div>
          {!events && (
            <>
              <Skeleton className={cn(statusLayout, 'h-5.5 w-22')} />
              <div className={statsLayout}>
                <Skeleton className="my-0.5 h-3 w-10" />
                <Skeleton className="my-0.5 h-3 w-22" />
                <Skeleton className="my-0.5 hidden h-3 w-18 @md:block" />
                <Skeleton className="my-0.5 ml-auto h-3 w-14" />
              </div>
            </>
          )}
          <Skeleton data-event-only={events} className={cn(timeLayout, 'my-0.5 h-3 w-24 max-w-full')} />
          <Skeleton className={cn(chevronLayout, 'size-3 justify-self-center rounded-sm')} />
        </div>
      </div>
    </Loading>
  </Card>
)
