import { Skeleton } from '@/components/ui/skeleton'
import { Loading } from '@/ui/Loading'
import { mobileBreakdown, usageLayout, usageMetric, usageMetrics, usageRow } from './layout'

export const UsageSkeleton = () => (
  <Loading label="usage" className={usageLayout}>
    <div className={usageMetrics}>
      {[1, 2, 3, 4].map((key) => (
        <div key={key} className={usageMetric}>
          <Skeleton className="my-1 h-3 w-24" />
          <Skeleton className="h-8 w-28" />
          <Skeleton className="my-1 h-3 w-full max-w-32" />
        </div>
      ))}
    </div>
    <div>
      <Skeleton className="h-9 rounded-lg bg-muted" />
      {[1, 2, 3].map((key) => (
        <div key={key} className={usageRow}>
          <div className="flex items-center gap-3">
            <Skeleton className="size-6 shrink-0 rounded-md" />
            <Skeleton className="h-3 w-3/5 max-w-28" />
          </div>
          {[1, 2, 3, 4].map((column) => (
            <Skeleton key={column} className="hidden h-3 w-3/4 justify-self-end lg:block" />
          ))}
          <Skeleton className="h-3 w-14 justify-self-end" />
          <Skeleton className="size-3" />
          <div className={mobileBreakdown}>
            {[1, 2, 3].map((column) => (
              <Skeleton key={column} className="h-8 w-4/5 last:justify-self-end" />
            ))}
          </div>
        </div>
      ))}
    </div>
  </Loading>
)
