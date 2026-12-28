import { dateTime, type Workspace } from '@/api'
import { Dialog } from '@/ui/Dialog'
import { ListSkeleton } from '@/ui/Loading'
import { Notice } from '@/ui/Notice'
import { Portrait } from '@/ui/Portrait'

export type Notification = {
  id: string
  bot_id: string
  title: string
  text: string
  occurred_at: string
}
type Props = {
  workspace: Workspace
  notifications?: Notification[]
  error: Error | null
  close: () => void
}
export const Notifications = ({ workspace, notifications, error, close }: Props) => (
  <Dialog title="Notifications" onClose={close}>
    {error || !notifications ? (
      error ? (
        <Notice error={error} />
      ) : (
        <ListSkeleton label="notifications" />
      )
    ) : notifications.length ? (
      notifications.map((item) => {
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
)
