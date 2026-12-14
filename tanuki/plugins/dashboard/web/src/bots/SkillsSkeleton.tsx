import { Card } from '@/components/ui/card'
import { Skeleton } from '@/components/ui/skeleton'
import { Loading } from '@/ui/Loading'

export const SkillsSkeleton = ({ canEdit }: { canEdit: boolean }) => (
  <Loading label="custom skills" className="grid gap-4" count={3}>
    <Card className="gap-2 p-4">
      <div className="flex items-center justify-between gap-3">
        <Skeleton className="my-0.75 h-3.5 w-2/5 max-w-40" />
        {canEdit && <Skeleton className="h-8 w-17" />}
      </div>
      <div className="grid gap-2 py-1">
        <Skeleton className="h-3 w-4/5" />
        <Skeleton className="h-3 w-1/2 @2xl:hidden" />
      </div>
      <Skeleton className="mt-1.5 mb-0.5 h-3 w-12" />
    </Card>
  </Loading>
)
