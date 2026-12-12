import { useQuery } from '@tanstack/react-query'
import { lazy, Suspense, useState } from 'react'
import { Bell } from 'lucide-react'
import { base, request, dateTime, type Workspace } from './api'
import { Button } from '@/components/ui/button'
import { Notice } from './ui/Notice'
const Dialog = lazy(() => import('./ui/Dialog').then((m) => ({ default: m.Dialog })))
type Notification = { id: string; bot_id: string; title: string; text: string; occurred_at: string }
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
        className="relative"
        aria-label={unread ? 'Notifications, new results' : 'Notifications'}
        variant="ghost"
        size="icon-sm"
        onClick={() => setOpen(true)}
      >
        <Bell />
        {unread && <span className="absolute top-1 right-1 size-2 rounded-full bg-primary" />}
      </Button>
      {open && (
        <Suspense fallback={<Notice loading />}>
          <Dialog
            title="Notifications"
            onClose={() => {
              setOpen(false)
              if (newest) {
                localStorage.setItem(key, newest)
                setRead(newest)
              }
            }}
          >
            {error || !data ? (
              <Notice error={error} loading />
            ) : data.length ? (
              data.map((item) => (
                <article key={item.id} className="grid gap-2 py-4 border-b">
                  <h2>{item.title}</h2>
                  <p className="text-muted-foreground text-xs">
                    {workspace.bots.find((bot) => bot.id === item.bot_id)?.display_name} ·{' '}
                    {dateTime(item.occurred_at)}
                  </p>
                  <p className="whitespace-pre-wrap wrap-anywhere leading-relaxed">{item.text}</p>
                </article>
              ))
            ) : (
              <Notice>Choose Dashboard notification in a schedule to see recent results here.</Notice>
            )}
          </Dialog>
        </Suspense>
      )}
    </>
  )
}
