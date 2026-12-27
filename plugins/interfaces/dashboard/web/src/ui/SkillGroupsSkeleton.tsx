import { Skeleton } from '@/components/ui/skeleton'
import { Loading } from './Loading'

export const SkillGroupsSkeleton = ({ count }: { count: number }) => (
  <Loading label="skill sources" count={count} className="divide-y rounded-xl border bg-card">
    <div className="grid gap-3 p-4">
      <div className="flex h-5 items-center gap-2">
        <Skeleton className="size-4" />
        <Skeleton className="h-4 w-28" />
        <Skeleton className="h-5 w-16 rounded-full" />
        <Skeleton className="ml-auto size-3.5" />
      </div>
      <div className="flex gap-2">
        <Skeleton className="h-8 w-32" />
        <Skeleton className="h-8 w-24" />
      </div>
    </div>
  </Loading>
)
