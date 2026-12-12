import { lazy, Suspense, useEffect, useState } from 'react'
import {
  Bot as BotIcon,
  Workflow,
  Activity,
  MessagesSquare,
  RefreshCw,
  Palette,
  LogOut,
} from 'lucide-react'
import { Avatar, AvatarFallback } from '@/components/ui/avatar'
import {
  Sidebar,
  SidebarProvider,
  SidebarContent,
  SidebarTrigger,
  SidebarInset,
  SidebarGroup,
  SidebarGroupLabel,
  SidebarFooter,
  SidebarHeader,
  SidebarMenu,
  SidebarMenuButton,
  SidebarMenuItem,
  SidebarMenuBadge,
  SidebarSeparator,
  useSidebar,
} from '@/components/ui/sidebar'
import { Separator } from '@/components/ui/separator'
import { cn } from '@/lib/utils'
import { client, hasToken, keys, label, setToken, type Workspace } from './api'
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
  { key: 'activity', title: 'Activity', icon: Activity },
  { key: 'workflows', title: 'Workflows', icon: Workflow },
]
const Appearance = lazy(() => import('./Appearance').then((m) => ({ default: m.Appearance })))
type Props = { workspace: Workspace }
export const Shell = ({ workspace }: Props) => (
  <SidebarProvider>
    <WorkspaceShell workspace={workspace} />
  </SidebarProvider>
)
const WorkspaceShell = ({ workspace }: Props) => {
  const [page, item, action] = useRoute()
  const { setOpenMobile } = useSidebar()
  const [appearance, setAppearance] = useState(false)
  const current = routes.find((entry) => entry.key === page) ?? routes[0]
  const split = current?.key === 'bots' || page === 'chat'
  const selected = workspace.bots.find((bot) => bot.name === item)
  const username = workspace.user.email.split('@')[0] ?? workspace.user.email
  const editor = page === 'workflows' && !!item
  useEffect(() => {
    document.title = (current?.title ?? 'Bots') + ' · Tanuki'
    window.scrollTo(0, 0)
  }, [current, item])
  return (
    <>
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
      <Sidebar collapsible="icon">
        <SidebarHeader className="p-3">
          <a
            href={href('bots')}
            className="flex h-10 items-center gap-2 truncate px-1 text-xl font-semibold tracking-tight group-data-[collapsible=icon]:justify-center group-data-[collapsible=icon]:px-0"
            onClick={() => setOpenMobile(false)}
            aria-label="Tanuki home"
          >
            <img src={mark} alt="" width={36} height={36} />
            <span className="group-data-[collapsible=icon]:hidden">Tanuki</span>
          </a>
        </SidebarHeader>
        <SidebarContent>
          <SidebarGroup className="px-3">
            <SidebarGroupLabel>Workspace</SidebarGroupLabel>
            <nav aria-label="Workspace">
              <SidebarMenu>
                {routes.map(({ key, title, icon: Icon }) => (
                  <SidebarMenuItem key={key}>
                    <SidebarMenuButton asChild tooltip={title} isActive={current?.key === key}>
                      <a
                        href={href(key)}
                        onClick={() => setOpenMobile(false)}
                        aria-label={title}
                        aria-current={current?.key === key ? 'page' : undefined}
                      >
                        <Icon aria-hidden />
                        <span className="group-data-[collapsible=icon]:hidden">{title}</span>
                      </a>
                    </SidebarMenuButton>
                    {key === 'bots' && (
                      <SidebarMenuBadge className="right-2 bg-foreground/5">
                        {workspace.bots.length}
                      </SidebarMenuBadge>
                    )}
                  </SidebarMenuItem>
                ))}
              </SidebarMenu>
            </nav>
          </SidebarGroup>
        </SidebarContent>
        <SidebarFooter className="gap-3 p-3">
          <SidebarMenuButton
            tooltip="Appearance"
            aria-label="Appearance"
            aria-haspopup="dialog"
            onClick={() => {
              setOpenMobile(false)
              setAppearance(true)
            }}
          >
            <Palette />
            <span className="group-data-[collapsible=icon]:hidden">Appearance</span>
          </SidebarMenuButton>
          <SidebarSeparator className="mx-0" />
          <div
            className="flex items-center gap-2.5 p-1 group-data-[collapsible=icon]:flex-col"
            title={workspace.user.email}
          >
            <Avatar>
              <AvatarFallback className="bg-primary/15 text-xs font-semibold text-primary">
                {username.slice(0, 2).toUpperCase()}
              </AvatarFallback>
            </Avatar>
            <div className="min-w-0 flex-1 group-data-[collapsible=icon]:hidden">
              <strong className="block truncate font-medium capitalize">
                {username.replaceAll(/[._]/g, ' ')}
              </strong>
              <span className="text-xs text-muted-foreground">
                {workspace.user.admin ? 'Administrator' : 'Member'}
              </span>
            </div>
            {hasToken() && (
              <Button
                aria-label="Sign out"
                variant="ghost"
                size="icon-sm"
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
        </SidebarFooter>
      </Sidebar>
      {appearance && (
        <Suspense fallback={null}>
          <Appearance onClose={() => setAppearance(false)} />
        </Suspense>
      )}
      <SidebarInset className="min-w-0">
        <header className="flex h-14 shrink-0 items-center gap-2 border-b px-3 text-sm md:h-16 md:gap-4 md:px-6">
          <SidebarTrigger className="size-8" aria-label="Toggle sidebar" />
          <Separator orientation="vertical" className="data-[orientation=vertical]:h-4" />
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
          <Inbox workspace={workspace} />
        </header>
        <div
          id="main"
          tabIndex={-1}
          className={cn(
            'outline-none',
            editor || split
              ? 'h-[calc(100dvh-3.5rem)] md:h-[calc(100dvh-4rem)]'
              : 'mx-auto w-full max-w-screen-2xl p-4 md:p-8 xl:p-12',
            editor && 'flex flex-col',
          )}
        >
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
        </div>
      </SidebarInset>
    </>
  )
}
