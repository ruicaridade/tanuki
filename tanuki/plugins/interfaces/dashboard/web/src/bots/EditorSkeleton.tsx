import { Skeleton } from '@/components/ui/skeleton'
import { Loading } from '@/ui/Loading'

export const EditorSkeleton = ({ label }: { label: string }) => (
  <Loading label={label} className="grid min-w-0 gap-2">
    <Skeleton className="h-5 w-28" />
    <div className="h-80 overflow-hidden rounded-lg border">
      <div className="flex gap-2 border-b p-2">
        <Skeleton className="h-7 w-24" />
        <Skeleton className="h-7 w-7" />
        <Skeleton className="h-7 w-7" />
      </div>
      <div className="grid gap-3 p-5">
        <Skeleton className="h-3 w-full" />
        <Skeleton className="h-3 w-5/6" />
        <Skeleton className="h-3 w-2/3" />
      </div>
    </div>
  </Loading>
)

export const SoulSkeleton = () => (
  <div className="grid gap-2">
    <Skeleton className="h-9 w-60 max-w-full" />
    <EditorSkeleton label="instructions" />
    <Skeleton className="h-4 w-20 justify-self-end" />
  </div>
)
