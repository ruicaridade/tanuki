import { Skeleton } from '@/components/ui/skeleton'
import { CardSkeleton } from '@/ui/Loading'
export const PageSkeleton = () => {
  return (
    <div className="mx-auto grid max-w-4xl gap-6">
      <Skeleton className="h-9 w-48" />
      <Skeleton className="h-11 w-full max-w-2xl" />
      <CardSkeleton label="system skills" />
    </div>
  )
}
