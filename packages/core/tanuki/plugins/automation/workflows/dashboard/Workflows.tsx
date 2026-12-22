import { ExtensionSlot } from '@/extensions/ExtensionSlot'
import { groups } from './groups'
import { WorkflowSkeleton, workflowGrid } from './WorkflowSkeleton'
import { PageSkeleton } from './PageSkeleton'
import { ListSkeleton } from '@/ui/Loading'
import { Skeleton } from '@/components/ui/skeleton'
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs'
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
  WorkflowOrigin,
  client,
  label,
  request,
  useWorkflows,
  type Bot,
  type Workspace,
  type Workflow,
} from './api'
import { go, href } from '@/navigation'
import { Notice } from '@/ui/Notice'
import { Button } from '@/components/ui/button'
import { Portrait } from '@/ui/Portrait'
import { Health } from './Health'
import { Editor } from './Editor'
import { Diagram } from './Diagram'
import { SystemRules } from './SystemRules'
import { WorkflowStatus } from './WorkflowStatus'
import { available, draftFor, run, schedule, statusOf, timing, titleOf, valueOf } from './workflow'
const Dialog = lazy(() => import('@/ui/Dialog').then((m) => ({ default: m.Dialog })))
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
    onSuccess: () => client.invalidateQueries({ queryKey: ['turns'] }),
  })
  if (item !== 'new' && query.error) {
    return <Notice error={query.error} retry={() => void query.refetch()} />
  }
  const loading = item !== 'new' && !query.data
  const workflows = (query.data ?? []).filter((row) =>
    workspace.bots.some((bot) => bot.id === row.bot_id && editable(bot)),
  )
  const group = groups.find(({ origin }) => origin === (item || WorkflowOrigin.User))
  const health = workspace.maintenance && item === 'health'
  const selected = health ? 'health' : (group?.origin ?? WorkflowOrigin.User)
  const system = workflows.filter((row) => row.subscription.origin === WorkflowOrigin.System)
  const current = workflows.find((row) => row.subscription.id === item)
  const reason = !available(workspace).length
    ? 'You need editor access to a bot to create a workflow.'
    : !workspace.triggers.length
      ? 'Enable a plugin with workflow triggers to get started.'
      : ''
  if (current?.subscription.origin === WorkflowOrigin.System) {
    return (
      <div className="mx-auto grid w-full max-w-4xl gap-5 px-4 py-8">
        <Button asChild variant="outline" className="justify-self-start">
          <a href={href('workflows', 'system')}>All system rules</a>
        </Button>
        <h1>System rule</h1>
        <SystemRules workspace={workspace} workflows={[current]} allRules={system} expanded />
      </div>
    )
  }
  if (item && !group && item !== 'health') {
    if (loading) {
      return <PageSkeleton item={item} />
    }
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
  const category =
    selected === WorkflowOrigin.System
      ? system
      : workflows.filter((row) => row.subscription.origin === selected)
  const rows = category.filter((row) =>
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
      <div className="flex min-h-9 justify-between items-center gap-2 flex-wrap">
        <h1>Workflows</h1>
        {!reason &&
          selected === WorkflowOrigin.User &&
          (loading ? <Skeleton className="h-9 w-36" /> : category.length > 0 && create)}
      </div>
      <Tabs
        value={selected}
        onValueChange={(value) => {
          setSearch('')
          execute.reset()
          if (value === WorkflowOrigin.User) {
            go('workflows')
          } else {
            go('workflows', value)
          }
        }}
        className="mt-5 gap-0"
      >
        <TabsList aria-label="Workflow views" variant="line" className="gap-2 overflow-x-auto sm:gap-6">
          {groups.map(({ origin, title }) => (
            <TabsTrigger key={origin} value={origin} className="gap-1 text-xs sm:gap-1.5 sm:text-sm">
              {title}
              <span className="min-w-6 text-center rounded-md bg-muted px-1.5 py-0.5 text-xs tabular-nums text-muted-foreground max-[350px]:sr-only">
                {loading ? '…' : workflows.filter((flow) => flow.subscription.origin === origin).length}
              </span>
            </TabsTrigger>
          ))}
          {workspace.maintenance && (
            <TabsTrigger value="health" className="text-xs sm:text-sm">
              Health
            </TabsTrigger>
          )}
        </TabsList>
        <TabsContent value="health" className="min-w-0">
          {loading ? (
            <ListSkeleton label="workflow health" />
          ) : (
            <Health workspace={workspace} workflows={workflows} />
          )}
        </TabsContent>
        <TabsContent value={selected === 'health' ? WorkflowOrigin.User : selected}>
          <div className="my-6 flex min-h-9 flex-wrap items-center justify-between gap-3">
            <p className="max-w-xl text-sm leading-relaxed text-muted-foreground">
              {group?.description}
            </p>
            {loading ? (
              <Skeleton className="h-9 w-full sm:max-w-64" />
            ) : (
              category.length > 0 && (
                <SearchInput
                  className="w-full flex-none sm:max-w-64"
                  placeholder={
                    selected === WorkflowOrigin.System ? 'Search rules or bots…' : 'Search workflows…'
                  }
                  aria-label="Search workflows"
                  value={search}
                  onChange={(e) => setSearch(e.target.value)}
                />
              )
            )}
          </div>
          {loading &&
            (selected === WorkflowOrigin.System ? (
              <ListSkeleton label="system rules" />
            ) : (
              <WorkflowSkeleton />
            ))}
          {!loading && reason && selected === WorkflowOrigin.User && <Notice>{reason}</Notice>}
          {!loading && !category.length && selected !== WorkflowOrigin.User && (
            <Notice>
              {selected === WorkflowOrigin.Bot
                ? 'No bot-created workflows yet.'
                : 'No system rules yet.'}
            </Notice>
          )}
          {!loading && !category.length && selected === WorkflowOrigin.User && !reason && (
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
              <ExtensionSlot name="workflows.run.actions" context={{ bot: execute.variables.bot }} />
            </p>
          )}
          {!rows.length && !!category.length && <Notice>No matches in this tab.</Notice>}
          {selected === WorkflowOrigin.System ? (
            <SystemRules workflows={rows} allRules={system} workspace={workspace} />
          ) : (
            <div className={workflowGrid}>
              {rows.map((workflow) => {
                const { subscription: sub } = workflow
                const bot = workspace.bots.find((b) => b.id === workflow.bot_id)
                if (!bot) {
                  return null
                }
                const scheduled = sub.event_type === schedule
                const trigger = workspace.triggers.find((t) => t.event_type === sub.event_type)
                const active = statusOf(workflow, workspace, bot) === 'Active'
                const info = scheduled
                  ? valueOf(sub.filter.conditions, 'run_at', '') ||
                    timing(valueOf(sub.filter.conditions, 'cron', '')).summary +
                      ' · ' +
                      valueOf(sub.filter.conditions, 'timezone', 'UTC')
                  : trigger
                    ? (trigger.scope && trigger.plugin !== 'bot' ? label(trigger.plugin) + ' · ' : '') +
                      triggerTitle(trigger)
                    : label(sub.event_type)
                const draft = draftFor(workspace, workflow)
                const canEdit = (sub.instruction || workflow.layout?.graph) && trigger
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
                        <WorkflowStatus workflow={workflow} workspace={workspace} bot={bot} />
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
                      {!canEdit && (
                        <span className="px-1 text-xs text-muted-foreground">
                          {trigger
                            ? 'Uses the bot’s profile without a custom task.'
                            : 'The trigger is unavailable.'}
                        </span>
                      )}
                      {canEdit && workspace.maintenance && (
                        <small className="truncate text-muted-foreground">
                          {workflow.maintenance === 'automatic'
                            ? 'Automatic maintenance'
                            : 'Manual maintenance'}
                        </small>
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
          )}
        </TabsContent>
      </Tabs>
      {deleting && (
        <Suspense
          fallback={
            <span role="status" className="sr-only">
              Opening confirmation…
            </span>
          }
        >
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
