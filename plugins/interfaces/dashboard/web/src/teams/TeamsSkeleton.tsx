import { SplitSkeleton } from '@/PageSkeleton'
import { CardSkeleton } from '@/ui/Loading'

export const teamLayout =
  'mx-auto grid w-full max-w-[52rem] gap-6 px-4 pt-4 pb-6 @lg:px-8 @lg:pt-7 @3xl:px-12 @3xl:pt-9'

export const TeamsSkeleton = ({ item }: { item?: string }) => (
  <SplitSkeleton item={item} label="teams">
    <div className={teamLayout}>
      <CardSkeleton label="team" />
    </div>
  </SplitSkeleton>
)
