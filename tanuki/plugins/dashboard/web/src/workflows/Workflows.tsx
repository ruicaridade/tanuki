import { Badge } from '@/components/ui/badge'
import { Card } from '@/components/ui/card'
import { SearchInput } from '@/ui/SearchInput'
import { triggerTitle } from './TriggerPicker'
import { lazy, Suspense, useState } from 'react'
import { Plus, Trash2, Play, ArrowUpRight } from 'lucide-react'
import { useMutation } from '@tanstack/react-query'
import {
  base,
  botPath,
  editable,
  client,
  keys,
  label,
  request,
  useWorkflows,
  type Bot,
  type Workspace,
  type Workflow,
} from '../api'
import { href } from '../navigation'
import { Notice } from '../ui/Notice'
import { Button } from '@/components/ui/button'
import { Portrait } from '../ui/Portrait'
import { Editor } from './Editor'
import { Diagram } from './Diagram'
import { available, draftFor, run, schedule, timing, titleOf, valueOf } from './workflow'
const Dialog = lazy(() => import('../ui/Dialog').then((m) => ({ default: m.Dialog })))
type Pair = { bot: Bot; workflow: Workflow }
export const Workflows = ({ workspace, item }: { workspace: Workspace; item?: string }) => {
  const query = useWorkflows(item !== 'new')
  const [deleting, setDeleting] = useState<Pair>()
  const [search, setSearch] = useState('')
  const remove = useMutation({
    mutationFn: ({ bot, workflow }: Pair) =>
      request(
        (workflow.draft ? base + botPath(bot) + '/drafts/' : botPath(bot) + '/subscriptions/') +
          workflow.subscription.id,
        'DELETE',
      ),
    onSuccess: async () => {
      setDeleting(undefined)
      await client.invalidateQueries()
    },
  })
  const execute = useMutation({
    mutationFn: ({ bot, workflow }: Pair) => run(bot, workflow.subscription.id),
    onSuccess: () => client.invalidateQueries({ queryKey: keys.turns }),
  })
  if (item !== 'new' && (query.error || !query.data)) {
    return <Notice error={query.error} loading retry={() => void query.refetch()} />
  }
  const workflows = (query.data ?? []).filter((row) =>
    workspace.bots.some((bot) => bot.id === row.bot_id && editable(bot)),
  )
  const current = workflows.find((row) => row.subscription.id === item)
  const reason = !available(workspace).length
    ? 'You need editor access to a bot to create a workflow.'
    : !workspace.triggers.length
      ? 'Enable a plugin with workflow triggers to get started.'
      : ''
  if (item) {
    if (reason || (!current && item !== 'new')) {
      return (
        <Notice>
          {reason || 'This workflow is unavailable.'}
          <Button asChild>
            <a href={href('workflows')}>Back to workflows</a>
          </Button>
        </Notice>
      )
    }
    return <Editor key={item} workflow={current} workspace={workspace} />
  }
  const rows = workflows.filter((row) =>
    [
      titleOf(row),
      row.subscription.event_type,
      workspace.bots.find((bot) => bot.id === row.bot_id)?.display_name,
    ]
      .join(' ')
      .toLowerCase()
      .includes(search.trim().toLowerCase()),
  )
  const create = (
    <Button asChild>
      <a href={href('workflows', 'new')}>
        <Plus />
        New workflow
      </a>
    </Button>
  )
  return (
    <>
      <div className="flex justify-between items-center gap-2 flex-wrap">
        <h1>Workflows</h1>
        {!reason && workflows.length > 0 && create}
      </div>
      <p className="mt-2 mb-6 leading-relaxed text-muted-foreground">
        Run bots on a schedule or when something happens in a connected app.
      </p>
      {reason && <Notice>{reason}</Notice>}
      {workflows.length > 0 && (
        <SearchInput
          className="mb-6 max-w-sm"
          placeholder="Search workflows…"
          aria-label="Search workflows"
          value={search}
          onChange={(e) => setSearch(e.target.value)}
        />
      )}
      {!workflows.length && !reason && (
        <Card className="grid justify-items-center gap-4 overflow-hidden pb-12 pt-0 text-center [&_p]:px-4">
          <div className="mb-4 w-full border-b bg-sidebar py-6">
            <Diagram workspace={workspace} draft={draftFor(workspace)} />
          </div>
          <h2>Create your first workflow</h2>
          <p className="text-muted-foreground max-w-sm">
            Try a daily briefing, or have a bot act when something changes in a connected app.
          </p>
          {create}
        </Card>
      )}
      {execute.error && <Notice error={execute.error} />}
      {execute.isSuccess && (
        <p role="status" className="mb-4">
          Run queued.{' '}
          <a
            className="text-primary underline"
            href={href('activity', 'turns', execute.variables.bot.id)}
          >
            Follow in Activity
          </a>
        </p>
      )}
      {!rows.length && !!workflows.length && <Notice>No matching workflows.</Notice>}
      <div className="grid grid-cols-1 gap-5 sm:grid-cols-2 lg:grid-cols-3">
        {rows.map((workflow) => {
          const { subscription: sub } = workflow
          const bot = workspace.bots.find((b) => b.id === workflow.bot_id)
          if (!bot) {
            return null
          }
          const scheduled = sub.event_type === schedule
          const trigger = workspace.triggers.find((t) => t.event_type === sub.event_type)
          const active =
            !workflow.draft &&
            trigger &&
            (!trigger.requires_connection || bot.connections.includes(trigger.plugin)) &&
            (!sub.expires_at || Date.parse(sub.expires_at) > Date.now())
          const info = scheduled
            ? timing(valueOf(sub.filter.conditions, 'cron', '')).summary +
              ' · ' +
              valueOf(sub.filter.conditions, 'timezone', 'UTC')
            : trigger
              ? (trigger.scope && trigger.plugin !== 'bot' ? label(trigger.plugin) + ' · ' : '') +
                triggerTitle(trigger)
              : label(sub.event_type)
          const draft = draftFor(workspace, workflow)
          const canEdit = sub.instruction && trigger
          return (
            <Card
              key={sub.id}
              className="relative min-w-0 gap-0 overflow-hidden py-0 shadow-xs transition-shadow has-[a:hover]:shadow-md"
            >
              <Diagram workspace={workspace} draft={draft} />
              <div className="grid gap-2 border-t p-4">
                <div className="flex items-center justify-between gap-2">
                  <h2 className="truncate" title={titleOf(workflow)}>
                    {canEdit ? (
                      <a
                        href={href('workflows', sub.id)}
                        className="after:absolute after:inset-0 hover:text-primary"
                      >
                        {titleOf(workflow)}
                      </a>
                    ) : (
                      titleOf(workflow)
                    )}
                  </h2>
                  {canEdit && (
                    <ArrowUpRight className="size-4 shrink-0 text-muted-foreground" aria-hidden />
                  )}
                </div>
                <p className="truncate text-sm text-muted-foreground" title={info}>
                  {info}
                </p>
                <div className="mt-2 flex items-center gap-2">
                  <Portrait bot={bot} size={24} />
                  <span className="truncate text-xs font-medium">{bot.display_name}</span>
                  <small className="shrink-0">· {draft.steps.length} steps</small>
                  <Badge
                    variant="secondary"
                    className={
                      active
                        ? 'ml-auto bg-success/10 text-success before:size-1.5 before:rounded-full before:bg-current'
                        : 'ml-auto'
                    }
                  >
                    {workflow.draft ? 'Draft' : active ? 'Active' : 'Unavailable'}
                  </Badge>
                </div>
              </div>
              <div className="relative mt-auto flex items-center gap-1 border-t p-2.5">
                {scheduled && active && (
                  <Button
                    variant="outline"
                    size="sm"
                    disabled={execute.isPending}
                    onClick={() => execute.mutate({ bot, workflow })}
                  >
                    <Play />
                    Run now
                  </Button>
                )}
                {canEdit && (
                  <Button variant="ghost" size="sm" asChild>
                    <a href={href('workflows', sub.id)}>Edit</a>
                  </Button>
                )}
                <Button
                  variant="ghost"
                  size="icon-sm"
                  className="ml-auto text-muted-foreground hover:text-destructive"
                  aria-label={'Delete ' + titleOf(workflow)}
                  onClick={() => setDeleting({ bot, workflow })}
                >
                  <Trash2 />
                </Button>
              </div>
            </Card>
          )
        })}
      </div>
      {deleting && (
        <Suspense fallback={<Notice loading />}>
          <Dialog title="Delete workflow?" onClose={() => setDeleting(undefined)}>
            <p className="mb-4">
              “{titleOf(deleting.workflow)}”{' '}
              {deleting.workflow.draft ? 'will be discarded.' : 'will stop triggering new runs.'} This
              can’t be undone.
            </p>
            {remove.error && <Notice error={remove.error} />}
            <div className="flex justify-end gap-3">
              <Button variant="ghost" onClick={() => setDeleting(undefined)}>
                Cancel
              </Button>
              <Button
                disabled={remove.isPending}
                variant="destructive"
                onClick={() => remove.mutate(deleting)}
              >
                Delete workflow
              </Button>
            </div>
          </Dialog>
        </Suspense>
      )}
    </>
  )
}
