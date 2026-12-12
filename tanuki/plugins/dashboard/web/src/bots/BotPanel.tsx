import { ArrowLeft, MessageSquarePlus } from 'lucide-react'
import { editable, type Workspace, type Bot, Level } from '../api'
import { href } from '../navigation'
import { Button } from '../ui/Button'
import { Notice } from '../ui/Notice'
import { AvatarEditor } from './AvatarEditor'
import { Profile, type ProfileDraft } from './Profile'
import { Access } from './Access'
import { botTabs } from '../extensions/registry'
import { Skills } from './Skills'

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
    <div className="bot-panel">
      {workspace.bots.length > 0 && (
        <a href={href('bots')} className="directory-back">
          <ArrowLeft size={16} />
          All bots
        </a>
      )}
      {bot ? (
        <>
          <header className="bot-heading">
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
              <h2 className="truncate">{bot.display_name}</h2>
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
          <nav className="tabs mb-6" aria-label="Bot settings">
            {tabs.map((tab) => (
              <a
                key={tab}
                href={href('bots', bot.name, tab.toLowerCase())}
                aria-current={tab === current ? 'page' : undefined}
              >
                {tab}
              </a>
            ))}
          </nav>
          {Panel ? (
            <Panel bot={bot} />
          ) : current === 'Access' && owner ? (
            <Access bot={bot} />
          ) : current === 'Skills' ? (
            <Skills bot={bot} />
          ) : (
            <Profile bot={bot} workspace={workspace} draft={draft} onChange={onChange} />
          )}
        </>
      ) : action === 'create' ? (
        <>
          <header className="bot-heading mb-6">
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
