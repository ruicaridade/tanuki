import { Skeleton } from '@/components/ui/skeleton'
import { Loading } from '@/ui/Loading'
import { RowsSkeleton } from '@/ui/Rows'

export const WorkflowSkeleton = () => <RowsSkeleton label="workflows" />

export const CanvasSkeleton = () => (
  <Loading label="workflow canvas" className="grid h-full min-h-72 flex-1 place-items-center">
    <div className="flex w-full max-w-md items-center justify-center px-6">
      <Skeleton className="h-14 w-24 rounded-xl" />
      <Skeleton className="h-0.5 w-1/6" />
      <Skeleton className="h-14 w-24 rounded-xl" />
      <Skeleton className="h-0.5 w-1/6" />
      <Skeleton className="h-14 w-24 rounded-xl" />
    </div>
  </Loading>
)
