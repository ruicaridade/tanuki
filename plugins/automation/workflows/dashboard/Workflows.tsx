import { ExtensionSlot } from '@/extensions/ExtensionSlot'
import { groups } from './groups'
import { PageSkeleton } from './PageSkeleton'
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs'
import { PageActions, PageToolbar } from '@/ui/PageHeader'
import { RowGroup } from '@/ui/Rows'
import { SearchInput } from '@/ui/SearchInput'
import { lazy, Suspense, useState } from 'react'
import { ChevronRight, Plus } from 'lucide-react'
import { useMutation } from '@tanstack/react-query'
import {
  base,
  botPath,
  editable,
  WorkflowOrigin,
  client,
  request,
  useWorkflows,
  type Bot,
  type Workspace,
  type Workflow,
} from './api'
import { go, href } from '@/navigation'
import { Notice } from '@/ui/Notice'
import { Button } from '@/components/ui/button'
import { Health } from './Health'
import { editor } from './editorPage'
import { Diagram } from './Diagram'
import { SystemRules } from './SystemRules'
import { WorkflowRow } from './WorkflowRow'
import { WorkflowSkeleton } from './WorkflowSkeleton'
import { available, draftFor, run, titleOf } from './workflow'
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
      <>
        <div className="flex h-12 shrink-0 items-center gap-2 border-b px-4 md:h-11">
          <a className="text-muted-foreground hover:text-foreground" href={href('workflows', 'system')}>
            All system rules
          </a>
          <ChevronRight aria-hidden className="size-3.5 text-muted-foreground" />
          <h1>System rule</h1>
        </div>
        <div className="min-h-0 flex-1 overflow-auto">
          <SystemRules workspace={workspace} workflows={[current]} allRules={system} expanded />
        </div>
      </>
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
    return (
      <Suspense fallback={<PageSkeleton item={item} />}>
        <editor.component key={item} workflow={current} workspace={workspace} />
      </Suspense>
    )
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
    <Button size="sm" asChild>
      <a href={href('workflows', 'new')}>
        <Plus />
        New workflow
      </a>
    </Button>
  )
  const empty = !loading && !category.length
  return (
    <>
      {!reason && <PageActions>{create}</PageActions>}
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
        className="gap-0"
      >
        <PageToolbar>
          <TabsList aria-label="Workflow views" variant="line">
            {groups.map(({ origin, title }) => (
              <TabsTrigger key={origin} value={origin}>
                {title}
                <span className="text-muted-foreground tabular-nums">
                  {loading
                    ? '…'
                    : workflows.filter((flow) => flow.subscription.origin === origin).length}
                </span>
              </TabsTrigger>
            ))}
            {workspace.maintenance && <TabsTrigger value="health">Health</TabsTrigger>}
          </TabsList>
          {selected !== 'health' && (
            <SearchInput
              className="max-sm:basis-full sm:ml-auto sm:max-w-56"
              placeholder={
                selected === WorkflowOrigin.System ? 'Search rules or bots…' : 'Search workflows…'
              }
              aria-label="Search workflows"
              value={search}
              onChange={(e) => setSearch(e.target.value)}
            />
          )}
        </PageToolbar>
        <TabsContent value="health" className="min-w-0">
          {loading ? <WorkflowSkeleton /> : <Health workspace={workspace} workflows={workflows} />}
        </TabsContent>
        <TabsContent value={selected === 'health' ? WorkflowOrigin.User : selected}>
          {loading && <WorkflowSkeleton />}
          {empty && reason && selected === WorkflowOrigin.User && <Notice>{reason}</Notice>}
          {empty && selected !== WorkflowOrigin.User && (
            <Notice>
              <p className="font-medium text-foreground">
                {selected === WorkflowOrigin.Bot
                  ? 'No bot-created workflows yet.'
                  : 'No system rules yet.'}
              </p>
              <p className="max-w-sm">{group?.description}</p>
            </Notice>
          )}
          {empty && selected === WorkflowOrigin.User && !reason && (
            <div className="mx-auto grid w-full max-w-md justify-items-center gap-2 px-4 py-16 text-center">
              <Diagram workspace={workspace} draft={draftFor(workspace)} />
              <h2 className="mt-4 text-base">Create your first workflow</h2>
              <p className="mb-3 max-w-sm leading-relaxed text-muted-foreground">
                Try a daily briefing, or have a bot act when something changes in a connected app.
              </p>
              {create}
            </div>
          )}
          {execute.error && <Notice error={execute.error} />}
          {execute.isSuccess && (
            <p role="status" className="border-b px-4 py-2.5 md:px-5">
              Run queued.{' '}
              <ExtensionSlot name="workflows.run.actions" context={{ bot: execute.variables.bot }} />
            </p>
          )}
          {!rows.length && !!category.length && <Notice>No matches in this tab.</Notice>}
          {selected === WorkflowOrigin.System ? (
            <SystemRules workflows={rows} allRules={system} workspace={workspace} />
          ) : (
            group &&
            rows.length > 0 && (
              <RowGroup title={group.title} count={rows.length}>
                {rows.map((workflow) => {
                  const bot = workspace.bots.find(({ id }) => id === workflow.bot_id)
                  return (
                    bot && (
                      <WorkflowRow
                        key={workflow.subscription.id}
                        workspace={workspace}
                        workflow={workflow}
                        bot={bot}
                        running={execute.isPending}
                        run={() => execute.mutate({ bot, workflow })}
                        remove={() => setDeleting({ bot, workflow })}
                      />
                    )
                  )
                })}
              </RowGroup>
            )
          )}
          {!loading && category.length > 0 && (
            <p className="px-5 py-5 text-xs text-muted-foreground">{group?.description}</p>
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
