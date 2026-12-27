import { Skeleton } from '@/components/ui/skeleton'
import { settingsLayout } from '@/ui/settingsLayout'
import { SkillGroupsSkeleton } from '@/ui/SkillGroupsSkeleton'
import { PackagesSkeleton } from './PackagesSkeleton'

export const PageSkeleton = () => (
  <div className={settingsLayout}>
    <div className="grid gap-3">
      <div className="grid gap-2 py-1">
        <Skeleton className="h-4 w-32" />
        <Skeleton className="h-4 w-5/6" />
      </div>
      <SkillGroupsSkeleton count={1} />
    </div>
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
