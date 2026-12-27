import { Skeleton } from '@/components/ui/skeleton'
import { CardSkeleton } from '@/ui/Loading'
import { settingsLayout } from '@/ui/settingsLayout'

export const PageSkeleton = () => (
  <div className={settingsLayout}>
    <Skeleton className="h-4 w-full max-w-xl" />
    <CardSkeleton label="computers" count={3} />
  </div>
)
