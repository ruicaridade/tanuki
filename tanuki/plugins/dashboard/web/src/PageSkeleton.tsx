import { Skeleton } from '@/components/ui/skeleton'
import { Detail, Directory, DirectoryHeader, DirectoryList, SplitView } from '@/ui/Directory'
import { ListSkeleton } from '@/ui/Loading'
import { BotSkeleton } from './bots/BotSkeleton'
import { ConnectionSkeleton, connectionLayout } from './connections/ConnectionSkeleton'
import type { ReactNode } from 'react'
export const SplitSkeleton = ({
  children,
  item,
  label,
  avatarClassName,
  filter,
  fullHeight,
  compact,
  options,
}: {
  children: ReactNode
  item?: string
  label: string
  avatarClassName?: string
  filter?: boolean
  fullHeight?: boolean
  compact?: boolean
  options?: boolean
}) => {
  return (
    <SplitView showDetail={!!item}>
      <Directory>
        <DirectoryHeader>
          <div className="flex items-center justify-between">
            <Skeleton className={compact ? 'h-6 w-36' : 'h-6 w-20'} />
            <Skeleton className={compact ? 'size-8' : 'h-8 w-24'} />
          </div>
          <div className="flex gap-2">
            <Skeleton className="h-9 flex-1" />
            {options && <Skeleton className="size-9" />}
          </div>
          {filter && <Skeleton className="h-9.5" />}
        </DirectoryHeader>
        <DirectoryList>
          <ListSkeleton label={label} avatarClassName={avatarClassName} />
        </DirectoryList>
      </Directory>
      <Detail className={!fullHeight ? '[scrollbar-gutter:stable]' : undefined}>{children}</Detail>
    </SplitView>
  )
}
type Props = { page: string; item?: string; action?: string }

export const PageSkeleton = ({ page, item, action }: Props) => {
  return (
    <SplitSkeleton
      item={item}
      label={page}
      options={page === 'bots'}
      compact={page === 'connections'}
      avatarClassName={page === 'bots' ? 'size-10.5 rounded-[28%]' : undefined}
    >
      {page === 'connections' ? (
        <div className={connectionLayout}>
          <Skeleton className="mb-5 h-5 w-28 min-[900px]:hidden" />
          <ConnectionSkeleton />
        </div>
      ) : (
        <BotSkeleton action={action} />
      )}
    </SplitSkeleton>
  )
}
