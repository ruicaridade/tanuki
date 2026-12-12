import { lazy, Suspense, useEffect, useState } from 'react'
import {
  Bot as BotIcon,
  Workflow,
  Activity,
  MessagesSquare,
  RefreshCw,
  Menu,
  Sun,
  Moon,
  LogOut,
  PanelLeft,
} from 'lucide-react'
import { client, hasToken, keys, label, setToken, type Workspace } from './api'
import { href, useRoute } from './navigation'
import { Button } from './ui/Button'
import { Notice } from './ui/Notice'
import { Bots } from './bots/Bots'
import mark from './mark.svg'
import { Inbox } from './Inbox'
const loadActivity = () => import('./activity/Activity').then((m) => ({ default: m.Activity }))
const ActivityPage = lazy(loadActivity)
const loadWorkflows = () => import('./workflows/Workflows').then((m) => ({ default: m.Workflows }))
const loadChat = () => import('./chat/Chat').then((m) => ({ default: m.Chat }))
const Workflows = lazy(loadWorkflows)
const Chat = lazy(loadChat)
const initialRoute = location.hash.split('/')[1]
if (initialRoute === 'activity') {
  void loadActivity()
}
if (initialRoute === 'workflows') {
  void loadWorkflows()
}
if (initialRoute === 'chat') {
  void loadChat()
}
const routes = [
  { key: 'bots', title: 'Bots', icon: BotIcon },
  { key: 'chat', title: 'Chat', icon: MessagesSquare },
  { key: 'activity', title: 'Activity', icon: Activity },
  { key: 'workflows', title: 'Workflows', icon: Workflow },
]
type Props = { workspace: Workspace; light: boolean; onTheme: () => void }
export const Shell = ({ workspace, light, onTheme }: Props) => {
  const [page, item, action] = useRoute()
  const [compact, setCompact] = useState(false)
  const [menu, setMenu] = useState(false)
  const current = routes.find((entry) => entry.key === page) ?? routes[0]
  const split = current?.key === 'bots' || page === 'chat'
  const selected = workspace.bots.find((bot) => bot.name === item)
  const username = workspace.user.email.split('@')[0] ?? workspace.user.email
  const editor = page === 'workflows' && !!item
  useEffect(() => {
    document.title = (current?.title ?? 'Bots') + ' · Tanuki'
    window.scrollTo(0, 0)
  }, [current, item])
  useEffect(() => {
    const close = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        setMenu(false)
      }
    }
    const media = window.matchMedia('(min-width: 768px)')
    const resized = () => setMenu(false)
    media.addEventListener('change', resized)
    window.addEventListener('keydown', close)
    return () => {
      window.removeEventListener('keydown', close)
      media.removeEventListener('change', resized)
    }
  }, [])
  return (
    <div className={'shell ' + (compact ? 'compact ' : '') + (menu ? 'menu-open' : '')}>
      <a
        className="skip"
        href="#main"
        onClick={(e) => {
          e.preventDefault()
          document.getElementById('main')?.focus()
        }}
      >
        Skip to content
      </a>
      {menu && <button className="scrim" aria-label="Close menu" onClick={() => setMenu(false)} />}
      <aside className="sidebar">
        <a className="brand" href={href('bots')} onClick={() => setMenu(false)} aria-label="Tanuki home">
          <img src={mark} alt="" width="38" height="38" />
          <span>Tanuki</span>
        </a>
        <nav aria-label="Workspace">
          <p className="eyebrow">Workspace</p>
          {routes.map(({ key, title, icon: Icon }) => (
            <a
              key={key}
              href={href(key)}
              onClick={() => setMenu(false)}
              aria-current={current?.key === key ? 'page' : undefined}
              aria-label={compact ? title : undefined}
              title={title}
            >
              <Icon size={18} aria-hidden />
              <span>{title}</span>
              {key === 'bots' && <small>{workspace.bots.length}</small>}
            </a>
          ))}
        </nav>
        <div className="side-footer">
          <button
            type="button"
            className="theme"
            aria-label={light ? 'Dark mode' : 'Light mode'}
            onClick={onTheme}
          >
            {light ? <Moon size={17} /> : <Sun size={17} />}
            <span>{light ? 'Dark' : 'Light'} mode</span>
          </button>
          <div className="account" title={workspace.user.email}>
            <b>{username.slice(0, 2).toUpperCase()}</b>
            <div className="min-w-0 flex-1">
              <strong className="block truncate capitalize">{username.replaceAll(/[._]/g, ' ')}</strong>
              <span className="text-xs text-muted-foreground">
                {workspace.user.admin ? 'Administrator' : 'Member'}
              </span>
            </div>
            {hasToken() && (
              <Button
                aria-label="Sign out"
                variant="ghost"
                size="smallIcon"
                onClick={() => {
                  setToken('')
                  client.clear()
                  location.replace(location.pathname)
                }}
              >
                <LogOut />
              </Button>
            )}
          </div>
        </div>
      </aside>
      <div className="body" inert={menu}>
        <header className="topbar">
          <Button
            className="max-md:hidden"
            variant="ghost"
            size="smallIcon"
            aria-label="Toggle sidebar"
            onClick={() => setCompact(!compact)}
          >
            <PanelLeft />
          </Button>
          <Button
            className="md:hidden"
            variant="ghost"
            size="smallIcon"
            aria-label="Open navigation"
            aria-expanded={menu}
            onClick={() => setMenu(true)}
          >
            <Menu />
          </Button>
          <span className="text-muted-foreground hidden sm:inline">Workspace</span>
          <span className="text-muted-foreground hidden sm:inline">/</span>
          <a className="font-medium" href={href(current?.key ?? 'bots')}>
            {current?.title}
          </a>
          {item && (
            <>
              <span className="text-muted-foreground">/</span>
              <span className="truncate">
                {page === 'workflows'
                  ? item === 'new'
                    ? 'New workflow'
                    : 'Editor'
                  : action === 'select'
                    ? 'New thread'
                    : action === 'create'
                      ? 'New bot'
                      : (selected?.display_name ?? label(item))}
              </span>
            </>
          )}
          <Button
            variant="ghost"
            size="sm"
            className="ml-auto"
            title="Refresh workspace"
            aria-label="Refresh workspace"
            onClick={() => {
              void client.invalidateQueries({ queryKey: keys.workspace })
              void client.invalidateQueries({ queryKey: keys.turns })
            }}
          >
            <RefreshCw />
          </Button>
          {workspace.plugins.includes('schedules') && <Inbox workspace={workspace} />}
        </header>
        <main id="main" tabIndex={-1} className={editor ? 'editor-page' : split ? 'split-page' : 'page'}>
          <Suspense fallback={<Notice loading />}>
            {page === 'workflows' ? (
              <Workflows workspace={workspace} item={item} />
            ) : page === 'activity' ? (
              <ActivityPage workspace={workspace} item={item} filter={action} />
            ) : page === 'chat' || (page === 'bots' && action === 'chat') ? (
              <Chat workspace={workspace} name={item} threadId={page === 'chat' ? action : undefined} />
            ) : (
              <Bots workspace={workspace} item={item} action={action} />
            )}
          </Suspense>
        </main>
      </div>
    </div>
  )
}
