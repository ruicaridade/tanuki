import { Skeleton } from '@/components/ui/skeleton'
import { groups } from './groups'
import { CanvasSkeleton, WorkflowSkeleton } from './WorkflowSkeleton'
import { ListSkeleton } from '@/ui/Loading'
export const isEditor = (item?: string) => !!item && !['system', 'bot', 'user', 'health'].includes(item)
export const PageSkeleton = ({ item }: { item?: string }) => {
  if (isEditor(item)) {
    return (
      <>
        <div className="border-b bg-card p-2 sm:p-3 md:px-6">
          <Skeleton className="h-9 lg:h-9.5" />
          <Skeleton className="mt-1 h-9.5 sm:mt-2 lg:hidden" />
        </div>
        <CanvasSkeleton />
      </>
    )
  }
  const group = groups.find(({ origin }) => origin === item) ?? groups[0]
  return (
    <>
      <div className="flex min-h-9 flex-wrap items-center justify-between gap-2">
        <h1>Workflows</h1>
        {group?.origin === 'user' && <Skeleton className="h-9 w-36" />}
      </div>
      <div className="mt-5 flex h-11 items-center gap-2 border-b px-1 sm:gap-6">
        <Skeleton className="h-4 w-30" />
        <Skeleton className="h-4 w-28" />
        <Skeleton className="h-4 w-22" />
      </div>
      <div className="my-6 flex min-h-9 flex-wrap items-center justify-between gap-3">
        <p className="max-w-xl text-sm leading-relaxed text-muted-foreground">{group?.description}</p>
        <Skeleton className="h-9 w-full sm:max-w-64" />
      </div>
      {item === 'system' ? <ListSkeleton label="system rules" /> : <WorkflowSkeleton />}
    </>
  )
}
