import { lazy, Suspense } from 'react'
import { DirectoryBack } from '@/ui/Directory'
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs'
import { ArrowLeft, MessageSquarePlus } from 'lucide-react'
import { editable, type Workspace, type Bot, Level } from '../api'
import { go, href } from '../navigation'
import { Button } from '@/components/ui/button'
import { Notice } from '../ui/Notice'
import { AvatarEditor } from './AvatarEditor'
import { Profile, type ProfileDraft } from './Profile'
import { Access } from './Access'
import { botTabs } from '../extensions/registry'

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
  const tabs = ['Profile', 'Skills', ...panels.map((panel) => panel.title), ...(owner ? ['Access'] : [])]
  const current = tabs.find((tab) => tab.toLowerCase() === action) ?? 'Profile'
  return (
    <div className="mx-auto w-full max-w-4xl p-5 pb-0 @lg:p-8 @lg:pb-0 @3xl:p-12 @3xl:pb-0">
      {workspace.bots.length > 0 && (
        <DirectoryBack href={href('bots')}>
          <ArrowLeft size={16} />
          All bots
        </DirectoryBack>
      )}
      {bot ? (
        <>
          <header className="flex items-center gap-3 pb-5 @lg:gap-5">
            <AvatarEditor
              bot={bot}
              avatar={draft?.avatar}
              onShuffle={
                current === 'Profile' && editable(bot) && !bot.builtin
                  ? (avatar) => onChange({ ...draft, avatar })
                  : undefined
              }
            />
            <div className="min-w-0 flex-1">
              <h2 className="truncate text-xl @lg:text-2xl">{bot.display_name}</h2>
              <p className="truncate text-muted-foreground">
                @{bot.name} <span className="mx-1">·</span>{' '}
                {bot.builtin
                  ? 'Built-in'
                  : owner
                    ? 'Owner'
                    : bot.level === Level.Edit
                      ? 'Editor'
                      : 'View only'}
              </p>
            </div>
            <Button variant="outline" asChild>
              <a href={href('chat', bot.name)}>
                <MessageSquarePlus />
                Chat
              </a>
            </Button>
          </header>
          <Tabs
            value={current}
            onValueChange={(tab) => go('bots', bot.name, tab.toLowerCase())}
            className="gap-6"
          >
            <TabsList aria-label="Bot settings" className="w-full @lg:w-fit">
              {tabs.map((tab) => (
                <TabsTrigger key={tab} value={tab} className="px-1 text-xs @lg:px-4 @lg:text-sm">
                  {tab}
                </TabsTrigger>
              ))}
            </TabsList>
            {tabs.map((tab) => (
              <TabsContent key={tab} value={tab} className="min-w-0 outline-offset-2">
                {current === tab &&
                  (Panel ? (
                    <Panel bot={bot} />
                  ) : current === 'Access' && owner ? (
                    <Access bot={bot} />
                  ) : current === 'Skills' ? (
                    <Suspense fallback={<Notice loading />}>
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
        <>
          <header className="mb-6 flex items-center gap-4">
            <AvatarEditor
              avatar={draft?.avatar}
              onShuffle={(avatar) => onChange({ ...draft, avatar })}
            />
            <h2>New bot</h2>
          </header>
          <Profile workspace={workspace} draft={draft} onChange={onChange} />
        </>
      ) : (
        <Notice>You don’t have access to this bot, or it has been removed.</Notice>
      )}
    </div>
  )
}
