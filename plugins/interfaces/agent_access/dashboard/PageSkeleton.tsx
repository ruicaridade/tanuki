import { Skeleton } from '@/components/ui/skeleton'
import { Loading } from '@/ui/Loading'
import { settingsCard, settingsLayout } from '@/ui/settingsLayout'

export const PageSkeleton = () => (
  <div className={settingsLayout}>
    <Skeleton className="h-4 w-full max-w-xl" />
    <Loading label="tokens" count={2} className={settingsCard}>
      <div className="grid gap-2 p-4">
        <Skeleton className="h-3 w-32" />
        <Skeleton className="h-3 w-56" />
      </div>
    </Loading>
  </div>
)
