import { ListPageSkeleton } from '@/PageSkeleton'
import { CardSkeleton } from '@/ui/Loading'

export const teamLayout =
  '@container mx-auto grid w-full max-w-3xl grid-cols-1 gap-9 px-4 py-6 md:px-8 md:py-8'

export const TeamsSkeleton = ({ item }: { item?: string }) =>
  item ? (
    <div className={teamLayout}>
      <CardSkeleton label="team" />
    </div>
  ) : (
    <ListPageSkeleton label="teams" />
  )
