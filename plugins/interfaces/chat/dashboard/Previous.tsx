import { useInfiniteQuery } from '@tanstack/react-query'
import { ArrowLeft } from 'lucide-react'
import { timeAgo, type Bot, type Workspace } from '@/api'
import { Button } from '@/components/ui/button'
import { href } from '@/navigation'
import { ListSkeleton } from '@/ui/Loading'
import { Notice } from '@/ui/Notice'
import { ThreadHeader } from './ThreadHeader'
import { Transcript } from './Transcript'
import { previousHistory, previousThreads } from './threads'

type Props = { bot: Bot; workspace: Workspace }

const Back = ({ to, children }: { to: string; children: string }) => (
  <Button size="sm" variant="ghost" asChild>
    <a href={to}>
      <ArrowLeft />
      {children}
    </a>
  </Button>
)

export const PreviousList = ({ bot, workspace }: Props) => {
  const threads = useInfiniteQuery(previousThreads(workspace.user.id, bot))
  const found = threads.data?.pages.flat() ?? []
  return (
    <div className="h-full overflow-auto px-4 py-4 md:px-8">
      <ThreadHeader place={{ bot }} status="Previous chats">
        <Back to={href('chat', bot.name)}>Back</Back>
      </ThreadHeader>
      <div className="mx-auto max-w-[44rem]">
        {threads.isPending && <ListSkeleton label="previous chats" />}
        {threads.error && <Notice error={threads.error} retry={() => void threads.refetch()} />}
        {threads.isSuccess && !found.length && <Notice>No previous chats.</Notice>}
        <ul className="grid gap-px">
          {found.map((thread) => (
            <li key={thread.id}>
              <a
                href={href('chat', bot.name, thread.id)}
                className="flex items-center gap-3 rounded-lg px-3 py-2 transition-colors duration-75 hover:bg-muted/70"
              >
                <span className="min-w-0 flex-1 truncate">{thread.title}</span>
                <small className="shrink-0 text-muted-foreground">{timeAgo(thread.updated_at)}</small>
              </a>
            </li>
          ))}
        </ul>
        {threads.hasNextPage && (
          <Button
            variant="ghost"
            className="w-full"
            disabled={threads.isFetchingNextPage}
            onClick={() => void threads.fetchNextPage()}
          >
            Older chats
          </Button>
        )}
      </div>
    </div>
  )
}

export const PreviousConversation = ({ bot, workspace, id }: Props & { id: string }) => {
  const history = useInfiniteQuery(previousHistory(workspace.user.id, bot, id))
  return (
    <div className="@container flex h-full flex-col">
      <ThreadHeader place={{ bot }} status="Previous chat">
        <Back to={href('chat', bot.name, 'previous')}>Previous chats</Back>
      </ThreadHeader>
      <Transcript
        bot={bot}
        workspace={workspace}
        history={history}
        empty={<Notice>These messages are no longer available.</Notice>}
      />
    </div>
  )
}
