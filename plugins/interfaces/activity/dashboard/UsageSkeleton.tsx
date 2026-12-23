import { Card } from '@/components/ui/card'
import { Skeleton } from '@/components/ui/skeleton'
import { Loading } from '@/ui/Loading'
import { mobileBreakdown, usageMetric, usageMetrics, usageRow } from './layout'

export const UsageSkeleton = () => (
  <Loading label="usage" className="grid gap-6">
    <div className={usageMetrics}>
      {[1, 2, 3, 4].map((key) => (
        <div key={key} className={usageMetric}>
          <Skeleton className="my-0.5 h-4 w-3/4 max-w-28 sm:h-3" />
          <Skeleton className={key === 1 ? 'h-9 w-32 sm:h-8' : 'h-6 w-20 sm:h-8 sm:w-28'} />
          <Skeleton className="col-span-full my-0.5 h-3 w-full max-w-36" />
        </div>
      ))}
    </div>
    <div>
      <Skeleton className="mb-3 h-6 w-36" />
      <Card className="gap-0 divide-y overflow-hidden py-0">
        <Skeleton className="hidden h-10 rounded-none lg:block" />
        {[1, 2, 3].map((key) => (
          <div key={key} className={usageRow}>
            <div className="flex items-center gap-3">
              <Skeleton className="size-9 shrink-0 rounded-xl" />
              <Skeleton className="h-4 w-3/5 max-w-28" />
            </div>
            {[1, 2, 3, 4].map((column) => (
              <Skeleton key={column} className="hidden h-3 w-3/4 justify-self-end lg:block" />
            ))}
            <Skeleton className="h-4 w-16 justify-self-end" />
            <Skeleton className="size-3" />
            <div className={mobileBreakdown}>
              {[1, 2, 3].map((column) => (
                <Skeleton key={column} className="h-10 w-4/5 last:justify-self-end" />
              ))}
            </div>
          </div>
        ))}
      </Card>
    </div>
  </Loading>
)
