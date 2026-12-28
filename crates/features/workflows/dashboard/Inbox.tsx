import { useQuery } from '@tanstack/react-query'
import { lazy, Suspense, useState } from 'react'
import { Bell } from 'lucide-react'
import { base, request, type Workspace } from '@/api'
import { Button } from '@/components/ui/button'
import type { Notification } from './Notifications'
const Notifications = lazy(() => import('./Notifications').then((m) => ({ default: m.Notifications })))
export const Inbox = ({ workspace }: { workspace: Workspace }) => {
  const [open, setOpen] = useState(false)
  const key = 'tanuki-inbox-' + workspace.user.id
  const [read, setRead] = useState(() => localStorage.getItem(key))
  const { data, error } = useQuery({
    queryKey: ['notifications'],
    queryFn: () => request<Notification[]>(base + '/notifications'),
    refetchInterval: 30000,
  })
  const newest = data?.[0]?.id
  const unread = !!newest && newest !== read
  return (
    <>
      <Button
        className="relative text-muted-foreground"
        aria-label={unread ? 'Notifications, new results' : 'Notifications'}
        variant="ghost"
        size="icon-sm"
        onClick={() => setOpen(true)}
      >
        <Bell />
        {unread && (
          <span className="absolute top-1 right-1 size-1.75 ring-2 ring-sidebar rounded-full bg-primary" />
        )}
      </Button>
      {open && (
        <Suspense
          fallback={
            <span role="status" className="sr-only">
              Opening notifications…
            </span>
          }
        >
          <Notifications
            workspace={workspace}
            notifications={data}
            error={error}
            close={() => {
              setOpen(false)
              if (newest) {
                localStorage.setItem(key, newest)
                setRead(newest)
              }
            }}
          />
        </Suspense>
      )}
    </>
  )
}
