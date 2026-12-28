import { Skeleton } from '@/components/ui/skeleton'
import { PageToolbar } from '@/ui/PageHeader'
import { FeedSkeleton } from './FeedSkeleton'
import { UsageSkeleton } from './UsageSkeleton'

export const PageSkeleton = ({ item }: { item?: string }) => (
  <>
    <PageToolbar>
      <Skeleton className="h-7 w-18 rounded-full" />
      <Skeleton className="h-7 w-19 rounded-full" />
      <Skeleton className="h-7 w-18 rounded-full" />
      <Skeleton className="h-8 w-full rounded-full sm:ml-auto sm:w-80" />
    </PageToolbar>
    {item === 'usage' ? <UsageSkeleton /> : <FeedSkeleton events={item === 'events'} />}
  </>
)
