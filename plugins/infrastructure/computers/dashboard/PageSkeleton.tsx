import { Skeleton } from '@/components/ui/skeleton'
import { CardSkeleton } from '@/ui/Loading'

export const PageSkeleton = () => (
  <div className="mx-auto grid max-w-4xl grid-cols-1 gap-6">
    <Skeleton className="h-9 w-44" />
    <Skeleton className="h-6 w-full max-w-xl" />
    <CardSkeleton label="computers" count={3} />
  </div>
)
