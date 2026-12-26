import { ChevronRight, LoaderCircle } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { timeAgo, usePages } from '../api'
import { href } from '../navigation'
import { ListSkeleton } from '../ui/Loading'
import { Notice } from '../ui/Notice'
import type { Team } from './teams'
import { summariesPerPage, threadsPath, untitled, type ThreadSummary } from './threads'

export const TeamThreads = ({ team }: { team: Team }) => {
  const threads = usePages<ThreadSummary>('team-threads', threadsPath(team), summariesPerPage, true)
  const found = threads.data?.pages.flat() ?? []
  return (
    <section className="grid gap-3" aria-label="Threads">
      <div>
        <h2 className="text-base">Threads</h2>
        <p className="mt-1 text-sm leading-relaxed text-muted-foreground">
          What the members did for each conversation. You see the work from your own chats and from
          public channels.
        </p>
      </div>
      {threads.isPending && <ListSkeleton label="threads" count={2} />}
      {threads.error && <Notice error={threads.error} retry={() => void threads.refetch()} />}
      {threads.data && !found.length && (
        <p className="rounded-xl border border-dashed px-4 py-6 text-center text-sm text-muted-foreground">
          Nothing yet. A thread starts when the leader hands work to the team.
        </p>
      )}
      {!!found.length && (
        <ul className="grid divide-y rounded-xl border bg-card">
          {found.map((thread) => (
            <li key={thread.id}>
              <a
                href={href('teams', team.name, thread.id)}
                className="flex items-center gap-3 px-4 py-2.5 transition-colors duration-75 hover:bg-muted/70"
              >
                <div className="min-w-0 flex-1">
                  <strong className="block truncate font-medium">{thread.title || untitled}</strong>
                  <small className="text-muted-foreground">{timeAgo(thread.updated_at)}</small>
                </div>
                {thread.working && (
                  <span className="flex items-center gap-1.5 text-xs text-muted-foreground">
                    <LoaderCircle size={14} className="animate-spin" aria-hidden />
                    Working
                  </span>
                )}
                <ChevronRight size={16} className="shrink-0 text-muted-foreground" aria-hidden />
              </a>
            </li>
          ))}
        </ul>
      )}
      {threads.hasNextPage && (
        <Button
          type="button"
          variant="outline"
          size="sm"
          className="justify-self-center"
          disabled={threads.isFetchingNextPage}
          onClick={() => void threads.fetchNextPage()}
        >
          Show older threads
        </Button>
      )}
    </section>
  )
}
