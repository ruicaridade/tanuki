import { useEffect } from 'react'
import { useInfiniteQuery, useMutation } from '@tanstack/react-query'
import { History as HistoryIcon, SquarePen } from 'lucide-react'
import { client, request, type Workspace } from '@/api'
import { href } from '@/navigation'
import { Button } from '@/components/ui/button'
import { Label } from '@/components/ui/label'
import { Switch } from '@/components/ui/switch'
import { Notice } from '@/ui/Notice'
import { Approvals } from './Approvals'
import { Composer } from './Composer'
import { ThreadHeader } from './ThreadHeader'
import { findWorking } from './readTimeline'
import { Transcript } from './Transcript'
import { Working } from './Working'
import {
  previousThreads,
  threadHistory,
  threadPath,
  ThreadStatus,
  type Place,
  type Thread,
} from './threads'

type Props = {
  place: Place
  workspace: Workspace
  draft: string
  onDraft: (text: string) => void
  onPrivate: (on: boolean) => void
}

const statusOf = (thread?: Thread | null, waitingForApproval?: boolean) => {
  if (waitingForApproval) {
    return 'Needs approval'
  }
  return thread?.status === ThreadStatus.NeedsInput ? 'Needs a reply' : undefined
}

export const Conversation = ({ place, workspace, draft, onDraft, onPrivate }: Props) => {
  const { bot, team } = place
  const isPrivate = place.audience === 'private'
  const query = threadHistory(workspace.user.id, place)
  const history = useInfiniteQuery(query)
  const previous = useInfiniteQuery({
    ...previousThreads(workspace.user.id, bot),
    enabled: isPrivate && !team,
  })
  const newest = history.data?.pages[0]
  const thread = newest?.thread
  const latest = newest?.messages[0]
  const approvals = newest?.approvals ?? []
  const refresh = () => client.invalidateQueries({ queryKey: query.queryKey })
  const send = useMutation({
    mutationFn: (text: string) => request<Thread>(threadPath(place), 'POST', { text }),
    onSuccess: async () => {
      onDraft('')
      void client.invalidateQueries({ queryKey: ['turns'] })
      await refresh()
    },
  })
  const stop = useMutation({
    mutationFn: () => request<Thread>(threadPath(place, '/stop'), 'POST'),
    onSettled: refresh,
  })
  const startFresh = useMutation({
    mutationFn: () => request<Thread>(threadPath(place, '/fresh'), 'POST'),
    onSettled: refresh,
  })
  useEffect(() => {
    if (latest?.outcome) {
      void client.invalidateQueries({ queryKey: ['memory'] })
      void client.invalidateQueries({ queryKey: ['turns'] })
    }
  }, [latest?.id, latest?.outcome])
  const running = findWorking(history.data?.pages.flatMap((page) => page.messages).reverse() ?? [])
  const working = thread?.status === ThreadStatus.Working
  const needsInput = thread?.status === ThreadStatus.NeedsInput
  const canStartFresh = !working && !!latest && latest.session_id === thread?.session_id
  const error = send.error ?? stop.error ?? startFresh.error
  return (
    <div className="@container flex h-full flex-col">
      <ThreadHeader place={place} status={statusOf(thread, !!approvals.length)}>
        {isPrivate && !team && !!previous.data?.pages[0]?.length && (
          <Button size="icon-sm" variant="ghost" title="Previous chats" asChild>
            <a href={href('chat', bot.name, 'previous')} aria-label="Previous chats">
              <HistoryIcon />
            </a>
          </Button>
        )}
        {canStartFresh && (
          <Button
            size="icon-sm"
            variant="ghost"
            title="Start fresh"
            aria-label="Start fresh"
            disabled={startFresh.isPending || send.isPending}
            onClick={() => startFresh.mutate()}
          >
            <SquarePen />
          </Button>
        )}
        <Label className="flex items-center gap-2 text-sm font-normal">
          Private
          <Switch checked={isPrivate} onCheckedChange={onPrivate} />
        </Label>
      </ThreadHeader>
      <Transcript
        bot={bot}
        workspace={workspace}
        history={history}
        sending={send.isPending ? send.variables : undefined}
        empty={
          <div className="mx-auto flex h-full min-h-40 max-w-md flex-col items-center justify-center text-center">
            <h2 className="font-display text-3xl font-bold">{team?.name ?? bot.display_name}</h2>
            <p className="mt-1 leading-relaxed wrap-anywhere text-muted-foreground">
              {team?.purpose ?? bot.description}
            </p>
          </div>
        }
      >
        {!!approvals.length && <Approvals approvals={approvals} onSettled={() => void refresh()} />}
      </Transcript>
      <div className="px-4 pt-1 pb-[max(1rem,env(safe-area-inset-bottom))] @lg:px-8 @lg:pb-6 [&>[role=alert]]:mx-auto [&>[role=alert]]:mb-2 [&>[role=alert]]:max-w-[44rem]">
        <Working bot={bot} message={running} awaitingApproval={!!approvals.length} />
        {error && <Notice error={error} />}
        <Composer
          bot={bot}
          placeholder={
            (needsInput ? 'Reply to ' : 'Message ') +
            (team?.name ?? bot.display_name) +
            (isPrivate ? ' privately…' : '…')
          }
          draft={draft}
          onDraft={onDraft}
          loading={history.isPending}
          sending={send.isPending}
          working={working}
          stopping={stop.isPending}
          onStop={() => stop.mutate()}
          onSend={() => send.mutate(draft.trim())}
        />
      </div>
    </div>
  )
}
