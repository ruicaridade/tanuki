import type { ReactNode } from 'react'
import { Skeleton } from '@/components/ui/skeleton'
import { Detail, Directory, DirectoryHeader, DirectoryList, SplitView } from '@/ui/Directory'
import { ListSkeleton } from '@/ui/Loading'
import { PageToolbar } from '@/ui/PageHeader'
import { RowsSkeleton } from '@/ui/Rows'

type SplitProps = {
  children: ReactNode
  item?: string
  label: string
  avatarClassName?: string
}

export const SplitSkeleton = ({ children, item, label, avatarClassName }: SplitProps) => (
  <SplitView showDetail={!!item}>
    <Directory>
      <DirectoryHeader>
        <div className="flex h-7 items-center justify-between">
          <Skeleton className="h-4 w-16" />
          <Skeleton className="size-6 rounded-full" />
        </div>
        <Skeleton className="h-8 rounded-full" />
      </DirectoryHeader>
      <DirectoryList>
        <ListSkeleton label={label} avatarClassName={avatarClassName} />
      </DirectoryList>
    </Directory>
    <Detail>{children}</Detail>
  </SplitView>
)

export const ListPageSkeleton = ({ label }: { label: string }) => (
  <>
    <PageToolbar>
      <Skeleton className="h-8 w-64 rounded-full" />
    </PageToolbar>
    <RowsSkeleton label={label} />
  </>
)
