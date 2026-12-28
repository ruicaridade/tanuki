import { Skeleton } from '@/components/ui/skeleton'
import { PageToolbar } from '@/ui/PageHeader'
import { RowsSkeleton } from '@/ui/Rows'
import { CanvasSkeleton } from './WorkflowSkeleton'

export const isEditor = (item?: string) => !!item && !['system', 'bot', 'user', 'health'].includes(item)
export const PageSkeleton = ({ item }: { item?: string }) => {
  if (isEditor(item)) {
    return (
      <>
        <div className="flex h-12 shrink-0 items-center gap-3 border-b px-4 md:h-11">
          <Skeleton className="size-5" />
          <Skeleton className="h-4 w-40" />
          <Skeleton className="ml-auto h-7 w-32 rounded-full" />
        </div>
        <CanvasSkeleton />
      </>
    )
  }
  return (
    <>
      <PageToolbar>
        <Skeleton className="h-7 w-26 rounded-full pointer-coarse:h-8" />
        <Skeleton className="h-7 w-25 rounded-full pointer-coarse:h-8" />
        <Skeleton className="h-7 w-20 rounded-full pointer-coarse:h-8" />
        <Skeleton className="h-8 rounded-full max-sm:basis-full sm:ml-auto sm:w-56" />
      </PageToolbar>
      <RowsSkeleton label="workflows" />
    </>
  )
}
