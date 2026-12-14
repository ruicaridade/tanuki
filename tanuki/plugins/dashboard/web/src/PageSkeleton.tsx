import { Skeleton } from '@/components/ui/skeleton'
import { Detail, Directory, DirectoryHeader, DirectoryList, SplitView } from '@/ui/Directory'
import { CardSkeleton, ListSkeleton, Loading } from '@/ui/Loading'
import { BotSkeleton } from './bots/BotSkeleton'
import { MessagesSkeleton } from './chat/MessagesSkeleton'
import { ConnectionSkeleton, connectionLayout } from './connections/ConnectionSkeleton'
import { ActivityHeading } from './activity/ActivityHeading'
import { groups } from './workflows/groups'
import { UsageSkeleton } from './activity/UsageSkeleton'
import { activityFilters, botFilter, periodFilter, turnSearch } from './activity/layout'
import { FeedSkeleton } from './activity/FeedSkeleton'
import { CanvasSkeleton, WorkflowSkeleton } from './workflows/WorkflowSkeleton'
import { isEditor } from './layout'

type Props = { page: string; item?: string; action?: string }

export const PageSkeleton = ({ page, item, action }: Props) => {
  if (isEditor(page, item)) {
    return (
      <>
        <div className="border-b bg-card p-2 sm:p-3 md:px-6">
          <Skeleton className="h-9 lg:h-9.5" />
          <Skeleton className="mt-1 h-9.5 sm:mt-2 lg:hidden" />
        </div>
        <CanvasSkeleton />
      </>
    )
  }
  if (page === 'skills') {
    return (
      <div className="mx-auto grid max-w-4xl gap-6">
        <Skeleton className="h-9 w-48" />
        <Skeleton className="h-11 w-full max-w-2xl" />
        <CardSkeleton label="system skills" />
      </div>
    )
  }
  if (page === 'activity') {
    return (
      <>
        <ActivityHeading>
          <Skeleton className="h-8 w-24" />
        </ActivityHeading>
        <div className="flex h-11 items-center gap-6 border-b px-1">
          <Skeleton className="h-4 w-15" />
          <Skeleton className="h-4 w-16" />
          <Skeleton className="h-4 w-16" />
        </div>
        <div className={activityFilters + ' my-5'}>
          {item !== 'usage' && (
            <Skeleton
              className={'h-9 min-w-0 flex-1 ' + (item === 'events' ? 'max-w-sm' : turnSearch)}
            />
          )}
          <Skeleton className={'h-9 ' + (item === 'events' ? 'w-32 sm:w-52' : botFilter)} />
          {item !== 'events' && <Skeleton className={'h-9 ' + periodFilter} />}
        </div>
        {item === 'usage' ? <UsageSkeleton /> : <FeedSkeleton events={item === 'events'} />}
      </>
    )
  }
  if (page === 'workflows') {
    const group = groups.find(({ origin }) => origin === item) ?? groups[0]
    return (
      <>
        <div className="flex min-h-9 flex-wrap items-center justify-between gap-2">
          <h1>Workflows</h1>
          {group?.origin === 'user' && <Skeleton className="h-9 w-36" />}
        </div>
        <div className="mt-5 flex h-11 items-center gap-2 border-b px-1 sm:gap-6">
          <Skeleton className="h-4 w-30" />
          <Skeleton className="h-4 w-28" />
          <Skeleton className="h-4 w-22" />
        </div>
        <div className="my-6 flex min-h-9 flex-wrap items-center justify-between gap-3">
          <p className="max-w-xl text-sm leading-relaxed text-muted-foreground">{group?.description}</p>
          <Skeleton className="h-9 w-full sm:max-w-64" />
        </div>
        {item === 'system' ? <ListSkeleton label="system rules" /> : <WorkflowSkeleton />}
      </>
    )
  }
  const chat = page === 'chat'
  return (
    <SplitView showDetail={!!item}>
      <Directory>
        <DirectoryHeader>
          <div className="flex items-center justify-between">
            <Skeleton className={page === 'connections' ? 'h-6 w-36' : 'h-6 w-20'} />
            <Skeleton className={page === 'connections' ? 'size-8' : 'h-8 w-24'} />
          </div>
          <div className="flex gap-2">
            <Skeleton className="h-9 flex-1" />
            {page === 'bots' && <Skeleton className="size-9" />}
          </div>
          {chat && <Skeleton className="h-9.5" />}
        </DirectoryHeader>
        <DirectoryList>
          <ListSkeleton
            label={chat ? 'threads' : page}
            avatarClassName={
              chat ? 'size-9.5 rounded-[28%]' : page === 'bots' ? 'size-10.5 rounded-[28%]' : undefined
            }
          />
        </DirectoryList>
      </Directory>
      <Detail className={!chat ? '[scrollbar-gutter:stable]' : undefined}>
        {page === 'connections' ? (
          <div className={connectionLayout}>
            <Skeleton className="mb-5 h-5 w-28 min-[900px]:hidden" />
            <ConnectionSkeleton />
          </div>
        ) : !chat ? (
          <BotSkeleton action={action} />
        ) : !item || action === 'select' ? (
          <div className="mx-auto grid max-w-[56rem] gap-6 px-5 py-4 @lg:px-10 @lg:py-12 @3xl:py-18">
            <Skeleton className="h-16 w-1/2" />
            <Loading
              label="available bots"
              count={3}
              className="grid gap-3 @sm:grid-cols-2 @2xl:grid-cols-3 @lg:gap-4"
            >
              <Skeleton className="h-24 rounded-2xl @sm:h-48" />
            </Loading>
          </div>
        ) : (
          <div className="flex h-full flex-col">
            <div className="flex items-center gap-2 border-b bg-card p-3 @lg:gap-3 @lg:px-7 @lg:py-5">
              <Skeleton className="size-4.5 min-[900px]:hidden" />
              <Skeleton className="size-9.5 rounded-[28%]" />
              <div className="grid h-10 flex-1 content-center gap-2">
                <Skeleton className="h-4 w-3/5 max-w-48" />
                <Skeleton className="h-3 w-1/2 max-w-28" />
              </div>
            </div>
            <div className="min-h-0 flex-1 overflow-hidden px-4 @lg:px-8">
              <MessagesSkeleton />
            </div>
            <div className="px-4 pt-4 pb-[max(1rem,env(safe-area-inset-bottom))] @lg:px-8 @lg:pb-8">
              <Skeleton className="mx-auto h-28.5 max-w-3xl rounded-2xl @lg:h-30.5" />
            </div>
          </div>
        )}
      </Detail>
    </SplitView>
  )
}
