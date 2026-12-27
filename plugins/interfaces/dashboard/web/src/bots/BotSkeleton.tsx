import { Skeleton } from '@/components/ui/skeleton'
import { CardSkeleton, ListSkeleton, Loading } from '@/ui/Loading'
import { PageToolbar } from '@/ui/PageHeader'
import { SoulSkeleton } from './EditorSkeleton'

export const botLayout = 'mx-auto w-full max-w-3xl px-4 py-6 @3xl:px-8 @3xl:py-8'
export const profileLayout =
  'relative mx-auto grid w-full max-w-[68rem] grid-cols-1 gap-8 px-4 pt-12 pb-9 @3xl:px-8 @4xl:grid-cols-[minmax(0,1fr)_16.5rem] @4xl:gap-12'
export const railLayout = 'min-w-0 @max-4xl:border-t @max-4xl:pt-6 @4xl:pt-16'

export const TabsSkeleton = ({ widths }: { widths: string[] }) => (
  <PageToolbar>
    {widths.map((width) => (
      <Skeleton key={width} className={'h-7 rounded-full pointer-coarse:h-8 ' + width} />
    ))}
  </PageToolbar>
)

export const BotSkeleton = ({ action }: { action?: string }) => (
  <div className="@container h-full">
    {action !== 'create' && <TabsSkeleton widths={['w-15', 'w-14', 'w-24', 'w-22', 'w-17']} />}
    {action && !['profile', 'create'].includes(action) ? (
      <div className={botLayout}>
        {action === 'connections' ? (
          <ListSkeleton label="bot connections" />
        ) : (
          <CardSkeleton label={action} />
        )}
      </div>
    ) : (
      <Loading label="bot settings" className={profileLayout}>
        <div>
          <Skeleton className="size-16 rounded-[28%]" />
          <Skeleton className="mt-5 h-7 w-48" />
          <Skeleton className="mt-3 mb-10 h-4 w-4/5" />
          <SoulSkeleton />
        </div>
        <div className={railLayout + ' grid content-start gap-4'}>
          <Skeleton className="h-3 w-16" />
          <Skeleton className="h-3.5 w-40" />
          <Skeleton className="h-3.5 w-36" />
          <Skeleton className="h-3.5 w-44" />
          <Skeleton className="h-3.5 w-32" />
        </div>
      </Loading>
    )}
  </div>
)
