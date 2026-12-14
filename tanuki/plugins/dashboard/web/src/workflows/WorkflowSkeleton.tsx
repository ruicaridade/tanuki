import { Skeleton } from '@/components/ui/skeleton'
import { Loading } from '@/ui/Loading'

export const workflowGrid = 'grid grid-cols-1 gap-5 sm:grid-cols-2 lg:grid-cols-3'

const nodes = (
  <div className="flex h-32 items-center justify-center bg-sidebar px-6">
    <Skeleton className="size-11 rounded-xl" />
    <Skeleton className="h-0.5 w-1/5" />
    <Skeleton className="size-11 rounded-xl" />
    <Skeleton className="h-0.5 w-1/5" />
    <Skeleton className="size-11 rounded-xl" />
  </div>
)

export const WorkflowSkeleton = () => (
  <Loading label="workflows" count={6} className={workflowGrid}>
    <div className="overflow-hidden rounded-xl border bg-card shadow-xs">
      {nodes}
      <div className="grid gap-2 border-t p-4">
        <Skeleton className="my-1 h-4 w-2/3" />
        <Skeleton className="my-1 h-3 w-5/6" />
        <div className="mt-2 flex items-center gap-2">
          <Skeleton className="size-6 rounded-md" />
          <Skeleton className="h-3 w-2/5" />
          <Skeleton className="ml-auto h-5 w-16 rounded-full" />
        </div>
      </div>
      <div className="flex items-center justify-between border-t p-2.5">
        <Skeleton className="h-8 w-24" />
        <Skeleton className="mx-2 size-4 rounded-sm" />
      </div>
    </div>
  </Loading>
)

export const CanvasSkeleton = () => (
  <Loading label="workflow canvas" className="grid h-full min-h-72 flex-1 place-items-center bg-sidebar">
    <div className="w-full max-w-md">{nodes}</div>
  </Loading>
)
