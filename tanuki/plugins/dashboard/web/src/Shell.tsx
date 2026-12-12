import { lazy, Suspense, useEffect, useState } from 'react'
import {
  Bot as BotIcon,
  Workflow,
  Activity,
  MessagesSquare,
  Search,
  ChevronDown,
  Palette,
  RefreshCw,
  LogOut,
} from 'lucide-react'
import { DropdownMenu } from 'radix-ui'
import { Avatar, AvatarFallback } from '@/components/ui/avatar'
import { client, hasToken, setToken, type Workspace } from './api'
import { href, useRoute } from './navigation'
import { Button } from '@/components/ui/button'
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
  { key: 'workflows', title: 'Workflows', icon: Workflow },
  { key: 'activity', title: 'Activity', icon: Activity },
]
const Appearance = lazy(() => import('./Appearance').then((m) => ({ default: m.Appearance })))
const Jump = lazy(() => import('./Jump').then((m) => ({ default: m.Jump })))
const menuItem =
  'flex cursor-pointer items-center gap-2.5 rounded-md px-2.5 py-2 outline-none focus:bg-accent [&_svg]:size-4'
export const Shell = ({ workspace }: { workspace: Workspace }) => {
  const [page, item, action] = useRoute()
  const [appearance, setAppearance] = useState(false)
  const [search, setSearch] = useState(false)
  const chat = page === 'chat' || (page === 'bots' && action === 'chat')
  const current = routes.find((entry) => entry.key === (chat ? 'chat' : page)) ?? routes[0]
  const split = current?.key === 'bots' || chat
  const username = workspace.user.email.split('@')[0] ?? workspace.user.email
  const editor = page === 'workflows' && !!item
  useEffect(() => {
    document.title = (current?.title ?? 'Bots') + ' · Tanuki'
  }, [current])
  useEffect(() => {
    const shortcut = (event: KeyboardEvent) => {
      if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 'k') {
        event.preventDefault()
        if (!event.repeat && !document.querySelector('[role="dialog"]')) {
          setSearch(true)
        }
      }
    }
    window.addEventListener('keydown', shortcut)
    return () => window.removeEventListener('keydown', shortcut)
  }, [])
  return (
    <div className="grid h-dvh grid-cols-[auto_1fr_auto] grid-rows-[3.5rem_minmax(0,1fr)_auto] md:grid-rows-[4rem_minmax(0,1fr)]">
      <a
        className="fixed -top-32 left-3 z-60 rounded-lg border bg-card p-3 focus:top-2"
        href="#main"
        onClick={(event) => {
          event.preventDefault()
          document.getElementById('main')?.focus()
        }}
      >
        Skip to content
      </a>

      <a
        href={href('bots')}
        className="flex items-center gap-2 border-b bg-card pl-4 pr-6 text-xl font-bold tracking-[-0.045em] md:px-6 lg:pr-10"
        aria-label="Tanuki home"
      >
        <img src={mark} alt="" width={36} height={36} /> Tanuki
      </a>
      <nav
        aria-label="Workspace"
        className="z-10 col-span-full row-start-3 flex justify-evenly border-t bg-card pb-[env(safe-area-inset-bottom)] md:col-span-1 md:col-start-2 md:row-start-1 md:justify-start md:gap-5 md:border-b md:border-t-0 md:pb-0 lg:gap-8"
      >
        {routes.map(({ key, title, icon: Icon }) => (
          <a
            key={key}
            href={href(key)}
            aria-current={current?.key === key ? 'page' : undefined}
            className="relative flex min-h-15 flex-1 flex-col items-center justify-center gap-1 text-xs font-medium text-muted-foreground transition-colors hover:text-foreground aria-[current]:text-foreground aria-[current]:after:absolute aria-[current]:after:inset-x-0 aria-[current]:after:bottom-0 aria-[current]:after:h-0.5 aria-[current]:after:bg-primary md:flex-none md:flex-row md:gap-2 md:text-sm [&[aria-current]_svg]:text-primary"
          >
            <Icon className="size-5 md:size-4.5" aria-hidden />
            {title}
          </a>
        ))}
      </nav>
      <div className="col-start-2 col-end-4 row-start-1 flex items-center justify-end gap-1 border-b bg-card pr-4 md:col-start-3 md:gap-3 md:pr-6">
        <Button
          variant="ghost"
          size="icon"
          title="Quick search"
          aria-label="Quick search"
          aria-haspopup="dialog"
          aria-keyshortcuts="Meta+k Control+k"
          className="text-muted-foreground lg:h-8 lg:w-44 lg:justify-start lg:border lg:bg-sidebar lg:px-2.5 lg:text-xs"
          onClick={() => setSearch(true)}
        >
          <Search />
          <span className="hidden lg:inline">Jump to…</span>
          <kbd className="ml-auto hidden rounded border bg-card px-1 font-sans text-[11px] lg:inline">
            {navigator.platform.includes('Mac') ? '⌘' : 'Ctrl'} K
          </kbd>
        </Button>
        <Inbox workspace={workspace} />
        <DropdownMenu.Root>
          <DropdownMenu.Trigger asChild>
            <Button
              variant="ghost"
              aria-label="Account and settings"
              className="gap-1.5 px-1 has-[>svg]:px-1"
            >
              <Avatar>
                <AvatarFallback className="bg-foreground text-xs font-semibold text-background">
                  {username.slice(0, 2).toUpperCase()}
                </AvatarFallback>
              </Avatar>
              <ChevronDown className="size-3.5 text-muted-foreground" />
            </Button>
          </DropdownMenu.Trigger>
          <DropdownMenu.Portal>
            <DropdownMenu.Content
              align="end"
              sideOffset={8}
              className="z-50 w-60 rounded-xl border bg-popover p-1 shadow-lg"
            >
              <DropdownMenu.Label className="grid p-2.5">
                <span className="truncate font-medium" title={workspace.user.email}>
                  {workspace.user.email}
                </span>
                <small>{workspace.user.admin ? 'Administrator' : 'Member'}</small>
              </DropdownMenu.Label>
              <DropdownMenu.Separator className="my-1 h-px bg-border" />
              <DropdownMenu.Item className={menuItem} onSelect={() => setAppearance(true)}>
                <Palette /> Appearance
              </DropdownMenu.Item>
              <DropdownMenu.Item className={menuItem} onSelect={() => void client.invalidateQueries()}>
                <RefreshCw />
                Refresh workspace
              </DropdownMenu.Item>
              {hasToken() && (
                <DropdownMenu.Item
                  className={menuItem}
                  onSelect={() => {
                    setToken('')
                    client.clear()
                    location.replace(location.pathname)
                  }}
                >
                  <LogOut />
                  Sign out
                </DropdownMenu.Item>
              )}
            </DropdownMenu.Content>
          </DropdownMenu.Portal>
        </DropdownMenu.Root>
      </div>
      <Suspense fallback={null}>
        {appearance && <Appearance onClose={() => setAppearance(false)} />}
        {search && <Jump workspace={workspace} routes={routes} onClose={() => setSearch(false)} />}
      </Suspense>
      <main
        id="main"
        tabIndex={-1}
        className="col-span-full row-start-2 min-w-0 overflow-auto outline-none"
      >
        <div
          className={
            editor
              ? 'flex h-full flex-col'
              : split
                ? 'h-full'
                : 'mx-auto w-full max-w-6xl px-4 py-7 md:px-8 md:py-10 lg:py-12'
          }
        >
          <Suspense fallback={<Notice loading />}>
            {page === 'workflows' ? (
              <Workflows workspace={workspace} item={item} />
            ) : page === 'activity' ? (
              <ActivityPage workspace={workspace} item={item} filter={action} />
            ) : chat ? (
              <Chat workspace={workspace} name={item} threadId={page === 'chat' ? action : undefined} />
            ) : (
              <Bots workspace={workspace} item={item} action={action} />
            )}
          </Suspense>
        </div>
      </main>
    </div>
  )
}
