import { Skeleton } from '@/components/ui/skeleton'
import { PageToolbar } from '@/ui/PageHeader'
import { RowsSkeleton } from '@/ui/Rows'

export const ListPageSkeleton = ({ label }: { label: string }) => (
  <>
    <PageToolbar>
      <Skeleton className="h-8 w-64 rounded-full" />
    </PageToolbar>
    <RowsSkeleton label={label} />
  </>
)
