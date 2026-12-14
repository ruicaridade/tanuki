import { panelLayout, bannerLayout } from './BotSkeleton'
import { ListSkeleton, CardSkeleton } from '@/ui/Loading'
import landscape from '../landscape.svg'
import { cn } from '@/lib/utils'
import { lazy, Suspense } from 'react'
import { DirectoryBack } from '@/ui/Directory'
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs'
import { ArrowLeft, MessageSquarePlus, Activity } from 'lucide-react'
import { editable, type Workspace, type Bot, Level } from '../api'
import { go, href } from '../navigation'
import { Button } from '@/components/ui/button'
import { Notice } from '../ui/Notice'
import { AvatarEditor } from './AvatarEditor'
import { Profile, type ProfileDraft } from './Profile'
import { Access } from './Access'
import { botTabs } from '../extensions/registry'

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
export const BotPanel = ({ workspace, bot, action, draft, onChange }: Props) => {
  const panels = bot ? botTabs(workspace, bot) : []
  const Panel = panels.find((panel) => panel.title.toLowerCase() === action)?.component
  const owner = bot?.level === Level.Owner
  const tabs = [
    'Profile',
    'Skills',
    'Connections',
    ...panels.map((panel) => panel.title),
    ...(owner ? ['Access'] : []),
  ]
  const current = tabs.find((tab) => tab.toLowerCase() === action) ?? 'Profile'
  const color = draft?.avatar?.color ?? bot?.avatar.color
  return (
    <div className={panelLayout}>
      {workspace.bots.length > 0 && (
        <DirectoryBack href={href('bots')}>
          <ArrowLeft size={16} />
          All bots
        </DirectoryBack>
      )}

      {(bot || action === 'create') && (
        <header>
          <img
            alt=""
            src={landscape}
            className={cn(
              bannerLayout,
              'dark:brightness-80',
              color === 'rose' || color === 'grape'
                ? '-hue-rotate-30'
                : (color === 'sky' || color === 'slate') && '-hue-rotate-75',
            )}
          />
          <div className="flex items-end gap-3 pb-5 @lg:gap-5 @lg:px-5">
            <div className="relative -mt-8 ml-2 self-start @lg:ml-0">
              <AvatarEditor
                bot={bot}
                avatar={draft?.avatar}
                onChange={
                  current === 'Profile' && (!bot || (editable(bot) && !bot.builtin))
                    ? (avatar) => onChange({ ...draft, avatar })
                    : undefined
                }
              />
            </div>
            <div className="min-w-0 flex-1 pt-3">
              <h2 className="truncate text-xl tracking-tight @lg:text-2xl">
                {bot?.display_name ?? 'New bot'}
              </h2>
              {bot && (
                <div className="flex items-center gap-2 text-xs text-muted-foreground @lg:text-sm">
                  <span className="truncate">@{bot.name}</span>
                  <span>·</span>
                  <span className="shrink-0">
                    {bot.builtin
                      ? 'Built-in'
                      : owner
                        ? 'Owner'
                        : bot.level === Level.Edit
                          ? 'Editor'
                          : 'View only'}
                  </span>
                </div>
              )}
            </div>
            {bot && (
              <div className="flex items-center gap-2 @lg:mb-1">
                <Button variant="outline" className="hidden @lg:inline-flex" asChild>
                  <a href={href('activity', 'turns', bot.id)}>
                    <Activity />
                    Activity
                  </a>
                </Button>
                <Button asChild>
                  <a href={href('chat', bot.name)}>
                    <MessageSquarePlus />
                    Chat
                  </a>
                </Button>
              </div>
            )}
          </div>
        </header>
      )}
      {bot ? (
        <>
          <Tabs
            value={current}
            onValueChange={(tab) => go('bots', bot.name, tab.toLowerCase())}
            className="gap-6"
          >
            <TabsList aria-label="Bot settings" variant="line" className="overflow-x-auto">
              {tabs.map((tab) => (
                <TabsTrigger key={tab} value={tab} className="max-@sm:text-xs">
                  {tab}
                </TabsTrigger>
              ))}
            </TabsList>
            {tabs.map((tab) => (
              <TabsContent key={tab} value={tab} className="min-w-0 pb-6 outline-offset-2">
                {current === tab &&
                  (Panel ? (
                    <Panel bot={bot} />
                  ) : current === 'Access' && owner ? (
                    <Access bot={bot} />
                  ) : current === 'Connections' ? (
                    <Suspense fallback={<ListSkeleton label="bot connections" />}>
                      <BotConnections bot={bot} workspace={workspace} />
                    </Suspense>
                  ) : current === 'Skills' ? (
                    <Suspense fallback={<CardSkeleton label="custom skills" />}>
                      <Skills bot={bot} />
                    </Suspense>
                  ) : (
                    <Profile bot={bot} workspace={workspace} draft={draft} onChange={onChange} />
                  ))}
              </TabsContent>
            ))}
          </Tabs>
        </>
      ) : action === 'create' ? (
        <Profile workspace={workspace} draft={draft} onChange={onChange} />
      ) : (
        <Notice>You don’t have access to this bot, or it has been removed.</Notice>
      )}
    </div>
  )
}
