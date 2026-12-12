import { type Workspace, type Bot, Level } from '../api'
import { href, go } from '../navigation'
import { Dialog } from '../ui/Dialog'
import { Notice } from '../ui/Notice'
import { Profile } from './Profile'
import { Access } from './Access'
import { Chat } from './Chat'
import { botTabs } from '../extensions/registry'
import { Skills } from './Skills'
type Props = { workspace: Workspace; bot?: Bot; action: string }
export const BotPanel = ({ workspace, bot, action }: Props) => {
  const panels = bot ? botTabs(workspace, bot) : []
  const Panel = panels.find((panel) => panel.title.toLowerCase() === action)?.component
  const owner = bot?.level === Level.Owner
  const tabs = [
    'Profile',
    'Chat',
    'Skills',
    ...panels.map((panel) => panel.title),
    ...(owner ? ['Access'] : []),
  ]
  return (
    <Dialog
      wide
      title={bot?.display_name ?? (action === 'create' ? 'New bot' : 'Bot unavailable')}
      onClose={() => go('bots')}
    >
      {bot ? (
        <>
          <nav className="tabs mb-5" aria-label="Bot settings">
            {tabs.map((tab) => (
              <a
                key={tab}
                href={href('bots', bot.name, tab.toLowerCase())}
                aria-current={tab.toLowerCase() === action ? 'page' : undefined}
              >
                {tab}
              </a>
            ))}
          </nav>
          {action === 'chat' ? (
            <Chat bot={bot} />
          ) : Panel ? (
            <Panel bot={bot} />
          ) : action === 'access' && owner ? (
            <Access bot={bot} />
          ) : action === 'skills' ? (
            <Skills bot={bot} />
          ) : (
            <Profile workspace={workspace} bot={bot} />
          )}
        </>
      ) : action === 'create' ? (
        <Profile workspace={workspace} />
      ) : (
        <Notice>You don’t have access to this bot, or it has been removed.</Notice>
      )}
    </Dialog>
  )
}
