import { Card } from '@/components/ui/card'
import { Skeleton } from '@/components/ui/skeleton'
import { Loading } from '@/ui/Loading'

export const PackagesSkeleton = () => (
  <div className="grid gap-4">
    <div className="grid gap-3 py-1">
      <Skeleton className="h-4 w-32" />
      <Skeleton className="h-3 w-5/6" />
      <Skeleton className="h-3 w-3/5 sm:hidden" />
    </div>
    <Card className="gap-0 overflow-hidden py-0 shadow-xs">
      <div className="flex items-center gap-3 p-4 sm:p-5">
        <Skeleton className="hidden size-10 rounded-xl sm:block" />
        <div className="grid flex-1 gap-2 py-1">
          <Skeleton className="h-4 w-3/4 max-w-40" />
          <Skeleton className="h-3 w-4/5 max-w-56" />
        </div>
        <Skeleton className="h-8 w-8 sm:w-28" />
        <Skeleton className="size-8" />
      </div>
      <Skeleton className="mx-4 mb-4 h-4 w-2/3 max-w-96 sm:mx-5" />
      <div className="flex flex-wrap items-center gap-3 border-y bg-muted/40 px-4 py-3 sm:px-5">
        <Skeleton className="mr-auto h-3.5 w-28" />
        <Skeleton className="h-8 w-24" />
        <Skeleton className="h-9 basis-full sm:max-w-64 sm:flex-1" />
      </div>
      <Loading label="skill packages" className="divide-y" count={3}>
        <div className="flex gap-3 p-4 sm:px-5">
          <Skeleton className="mt-0.5 size-4 rounded-sm" />
          <div className="grid flex-1 gap-3 py-1">
            <Skeleton className="h-3.5 w-2/5 max-w-36" />
            <Skeleton className="h-3 w-4/5 max-w-xl" />
          </div>
        </div>
      </Loading>
    </Card>
  </div>
)
