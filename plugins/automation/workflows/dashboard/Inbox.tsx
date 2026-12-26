import { ListSkeleton } from '@/ui/Loading'
import { useQuery } from '@tanstack/react-query'
import { lazy, Suspense, useState } from 'react'
import { Bell } from 'lucide-react'
import { base, request, dateTime, type Workspace } from '@/api'
import { Button } from '@/components/ui/button'
import { Portrait } from '@/ui/Portrait'
import { Notice } from '@/ui/Notice'
const Dialog = lazy(() => import('@/ui/Dialog').then((m) => ({ default: m.Dialog })))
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
              error ? (
                <Notice error={error} />
              ) : (
                <ListSkeleton label="notifications" />
              )
            ) : data.length ? (
              data.map((item) => {
                const bot = workspace.bots.find((bot) => bot.id === item.bot_id)
                return (
                  <article
                    key={item.id}
                    className="grid gap-2 border-b py-4 wrap-anywhere first:pt-0 last:border-0"
                  >
                    <div className="flex items-center gap-3">
                      {bot && <Portrait bot={bot} size={24} />}
                      <div>
                        <h2>{item.title}</h2>
                        <small>
                          {bot && bot.display_name + ' · '}
                          {dateTime(item.occurred_at)}
                        </small>
                      </div>
                    </div>
                    <p className="whitespace-pre-wrap leading-relaxed">{item.text}</p>
                  </article>
                )
              })
            ) : (
              <Notice>Workflow notifications will appear here.</Notice>
            )}
          </Dialog>
        </Suspense>
      )}
    </>
  )
}
