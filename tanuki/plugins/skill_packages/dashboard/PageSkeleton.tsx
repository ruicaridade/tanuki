import { Skeleton } from '@/components/ui/skeleton'
import { SkillGroupsSkeleton } from '@/ui/SkillGroups'
import { PackagesSkeleton } from './PackagesSkeleton'

export const PageSkeleton = () => (
  <div className="mx-auto grid max-w-4xl grid-cols-1 gap-6">
    <div className="flex flex-wrap items-center justify-between gap-3">
      <Skeleton className="h-9 w-44" />
      <Skeleton className="h-9 w-36" />
    </div>
    <Skeleton className="h-6 w-full max-w-xl" />
    <SkillGroupsSkeleton count={1} />
    <div className="grid gap-3">
      <div className="grid gap-2 py-1">
        <Skeleton className="h-4 w-32" />
        <Skeleton className="h-4 w-5/6" />
      </div>
      <SkillGroupsSkeleton count={2} />
    </div>
    <PackagesSkeleton />
  </div>
)
