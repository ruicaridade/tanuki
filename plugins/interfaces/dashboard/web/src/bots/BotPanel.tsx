import { ExtensionSlot } from '@/extensions/ExtensionSlot'
import { safely } from '@/extensions/loader'
import { Slot } from '@/extensions/Slot'
import { botLayout } from './BotSkeleton'
import { ListSkeleton, CardSkeleton } from '@/ui/Loading'
import { lazy, Suspense } from 'react'
import { PageActions, PageCrumb, PageToolbar } from '@/ui/PageHeader'
import { Portrait } from '@/ui/Portrait'
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs'
import { type Workspace, type Bot, Level } from '../api'
import { go } from '../navigation'
import { Notice } from '../ui/Notice'
import { Profile, type ProfileDraft } from './Profile'
import { TemplatePicker } from './TemplatePicker'
import { extensionsFor } from '../extensions/registry'

const Access = lazy(() => import('./Access').then((module) => ({ default: module.Access })))
const Permissions = lazy(() =>
  import('./Permissions').then((module) => ({ default: module.Permissions })),
)
const Approvals = lazy(() => import('./Permissions').then((module) => ({ default: module.Approvals })))
const BotConnections = lazy(() =>
  import('../connections/BotConnections').then((module) => ({ default: module.BotConnections })),
)
const Skills = lazy(() => import('./Skills').then((module) => ({ default: module.Skills })))

type Props = {
  workspace: Workspace
  bot?: Bot
  action: string
  draft?: ProfileDraft
  onChange: (draft?: ProfileDraft) => void
}
const reserved = new Set(['profile', 'skills', 'connections', 'permissions', 'access'])
export const BotPanel = ({ workspace, bot, action, draft, onChange }: Props) => {
  const extensions = extensionsFor(workspace)
  const owner = bot?.level === Level.Owner
  const tabs = [
    { key: 'profile', title: 'Profile' },
    { key: 'skills', title: 'Skills' },
    { key: 'connections', title: 'Connections' },
    ...extensions.flatMap(({ name, extension: { botTab: tab } }) =>
      bot && tab && safely(name, () => tab.visible?.(bot) ?? true, false) && !reserved.has(name)
        ? [{ key: name, title: tab.title }]
        : [],
    ),
    ...(owner
      ? [
          { key: 'permissions', title: 'Permissions' },
          { key: 'access', title: 'Access' },
        ]
      : bot
        ? [{ key: 'permissions', title: 'Approvals' }]
        : []),
  ]
  const current = tabs.find((tab) => tab.key === action)?.key ?? 'profile'
  const Panel = extensions.find(({ name }) => name === current && !reserved.has(name))?.extension.botTab
    ?.component
  const crumb = bot ? (
    <span className="flex min-w-0 items-center gap-2">
      <Portrait bot={bot} size={18} />
      <span className="truncate">{bot.display_name}</span>
    </span>
  ) : (
    action === 'create' && 'New bot'
  )
  const profile = <Profile bot={bot} workspace={workspace} draft={draft} onChange={onChange} />
  if (!bot) {
    return (
      <>
        <PageCrumb>{crumb}</PageCrumb>
        {action === 'create' ? (
          draft ? (
            profile
          ) : (
            <TemplatePicker workspace={workspace} onPick={onChange} />
          )
        ) : (
          <Notice>You don’t have access to this bot, or it has been removed.</Notice>
        )}
      </>
    )
  }
  return (
    <Tabs value={current} onValueChange={(tab) => go('bots', bot.name, tab)} className="h-full gap-0">
      <PageCrumb>{crumb}</PageCrumb>
      <PageActions>
        <ExtensionSlot name="bots.profile.actions" context={{ bot, workspace }} />
      </PageActions>
      <PageToolbar>
        <TabsList aria-label="Bot settings" variant="line">
          {tabs.map(({ key: tab, title }) => (
            <TabsTrigger key={tab} value={tab}>
              {title}
            </TabsTrigger>
          ))}
        </TabsList>
      </PageToolbar>
      <TabsContent value={current} className="@container min-w-0">
        {current === 'profile' ? (
          profile
        ) : (
          <div className={botLayout}>
            {Panel ? (
              <Slot name={current} fallback={<CardSkeleton label={current} />}>
                <Panel bot={bot} workspace={workspace} />
              </Slot>
            ) : current === 'permissions' && owner ? (
              <Suspense fallback={<ListSkeleton label="permissions" />}>
                <Permissions bot={bot} />
              </Suspense>
            ) : current === 'permissions' ? (
              <Suspense fallback={<ListSkeleton label="approvals" />}>
                <div className="grid gap-4">
                  <Approvals bot={bot} empty="Nothing is waiting for you to confirm." />
                </div>
              </Suspense>
            ) : current === 'access' && owner ? (
              <Suspense fallback={<ListSkeleton label="access" />}>
                <Access bot={bot} />
              </Suspense>
            ) : current === 'connections' ? (
              <Suspense fallback={<ListSkeleton label="bot connections" />}>
                <BotConnections bot={bot} workspace={workspace} />
              </Suspense>
            ) : (
              <Suspense fallback={<CardSkeleton label="custom skills" />}>
                <Skills bot={bot} />
              </Suspense>
            )}
          </div>
        )}
      </TabsContent>
    </Tabs>
  )
}
