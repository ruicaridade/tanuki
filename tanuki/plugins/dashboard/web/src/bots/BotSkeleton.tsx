import { Skeleton } from '@/components/ui/skeleton'
import { CardSkeleton, ListSkeleton, Loading } from '@/ui/Loading'

export const panelLayout =
  'mx-auto w-full max-w-[62rem] px-4 pt-4 @lg:px-8 @lg:pt-7 @3xl:px-12 @3xl:pt-9'
export const bannerLayout = 'h-26 w-full rounded-2xl object-cover @lg:h-32 @3xl:h-37'
export const profileSection =
  'grid min-w-0 grid-cols-1 gap-4 @2xl:grid-cols-[minmax(11rem,1fr)_minmax(0,2.4fr)] @2xl:gap-8'

const Field = ({ multiline = false }: { multiline?: boolean }) => (
  <div className="grid gap-2">
    <Skeleton className="my-0.5 h-4 w-24" />
    <Skeleton className={multiline ? 'h-16' : 'h-9'} />
  </div>
)

export const BotSkeleton = ({ action }: { action?: string }) => (
  <div className={panelLayout}>
    <Skeleton className="mb-5 h-5 w-20 min-[900px]:hidden" />
    <Skeleton className={bannerLayout} />
    <div className="flex items-end gap-3 pb-5 @lg:gap-5 @lg:px-5">
      <Skeleton className="-mt-8 ml-2 size-18 self-start rounded-[28%] bg-muted ring-4 ring-background @lg:ml-0 @lg:size-23" />
      <div className="flex-1 space-y-2 pt-3">
        <Skeleton className="h-6 w-1/2 max-w-44 @lg:h-7" />
        <Skeleton className="h-3 w-2/3 max-w-32 @lg:h-4" />
      </div>
      <div className="flex gap-2 @lg:mb-1">
        <Skeleton className="hidden h-9 w-24 @lg:block" />
        <Skeleton className="h-9 w-20" />
      </div>
    </div>
    <div className="mb-6 flex h-11 items-center gap-4 border-b px-1 sm:gap-6">
      <Skeleton className="h-4 w-12" />
      <Skeleton className="h-4 w-12" />
      <Skeleton className="h-4 w-23" />
      <Skeleton className="hidden h-4 w-14 @sm:block" />
      <Skeleton className="hidden h-4 w-12 @lg:block" />
    </div>
    {action === 'connections' ? (
      <ListSkeleton label="bot connections" />
    ) : action && !['profile', 'create'].includes(action) ? (
      <CardSkeleton label={action} />
    ) : (
      <Loading label="bot settings" className={profileSection}>
        <div className="space-y-2">
          <Skeleton className="h-5 w-20" />
          <Skeleton className="h-4 w-4/5" />
        </div>
        <div className="grid gap-4">
          <div className="grid gap-4 @lg:grid-cols-2">
            <Field />
            <Field />
          </div>
          <Field multiline />
        </div>
      </Loading>
    )}
  </div>
)
