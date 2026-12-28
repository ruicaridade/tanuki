import { useEffect, useState, type ReactNode } from 'react'
import { useQuery } from '@tanstack/react-query'
import {
  ArrowLeft,
  ChevronDown,
  LogOut,
  Palette,
  Plus,
  RefreshCw,
  Search,
  Settings,
  UsersRound,
  type LucideIcon,
} from 'lucide-react'
import { ExtensionSlot } from '@/extensions/ExtensionSlot'
import { Button } from '@/components/ui/button'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu'
import { client, hasToken, type Workspace } from './api'
import { conversationPaths } from './extensions/registry'
import type { Page } from './extensions/types'
import { sidebarItem } from './layout'
import { cn } from './lib/utils'
import mark from './mark.svg'
import { href } from './navigation'
import { signOut } from './session'
import { teamsQuery } from './teams/teams'
import { Portrait } from './ui/Portrait'

const Section = ({
  name,
  action,
  children,
}: {
  name: string
  action?: ReactNode
  children: ReactNode
}) => {
  const key = 'tanuki-sidebar-' + name.toLowerCase()
  const [open, setOpen] = useState(() => localStorage.getItem(key) !== 'closed')
  return (
    <section aria-label={name} className="mt-4 grid gap-px">
      <div className="group/section flex h-7 items-center pr-1">
        <button
          type="button"
          aria-expanded={open}
          className="flex h-6 items-center gap-1 rounded-md px-2 text-xs font-medium text-muted-foreground transition-colors hover:text-foreground focus-visible:outline-2 focus-visible:outline-ring"
          onClick={() => {
            localStorage.setItem(key, open ? 'closed' : 'open')
            setOpen(!open)
          }}
        >
          {name}
          <ChevronDown aria-hidden className={open ? 'size-3' : 'size-3 -rotate-90'} />
        </button>
        {action}
      </div>
      {open && children}
    </section>
  )
}

type ConversationProps = {
  name: string
  path: string[]
  settings: string[]
  current?: 'page'
  children: ReactNode
}

const Conversation = ({ name, path, settings, current, children }: ConversationProps) => (
  <div className="group/conversation relative">
    <a
      href={href(...path)}
      aria-current={current}
      className={cn(
        sidebarItem,
        'group-focus-within/conversation:pr-8 group-hover/conversation:bg-sidebar-accent/60 group-hover/conversation:pr-8 aria-[current=page]:group-hover/conversation:bg-sidebar-accent pointer-coarse:pr-8',
      )}
    >
      {children}
      <span className="truncate">{name}</span>
    </a>
    <Button
      asChild
      variant="ghost"
      size="icon-xs"
      className="absolute inset-y-0 right-1 my-auto size-5 opacity-0 group-hover/conversation:opacity-100 focus-visible:opacity-100 pointer-coarse:opacity-100"
    >
      <a href={href(...settings)} aria-label={name + ' settings'} title="Settings">
        <Settings />
      </a>
    </Button>
  </div>
)

let lastRoute = '#/'

type NavItem = Pick<Page, 'key' | 'title' | 'badge'> & { icon: LucideIcon }
type Props = {
  workspace: Workspace
  routes: Page[]
  current: string
  item?: string
  letters: Map<string, string>
  onSearch: () => void
  onAppearance: () => void
}

export const Sidebar = ({
  workspace,
  routes,
  current,
  item,
  letters,
  onSearch,
  onAppearance,
}: Props) => {
  const { user, logout_path: logoutPath } = workspace
  const modifier = navigator.platform.includes('Mac') ? '⌘' : 'Ctrl'
  const teams = useQuery(teamsQuery)
  const paths = conversationPaths(routes)
  const listed = routes.filter((page) => !page.conversations)
  const work = listed.filter((page) => page.section !== 'manage')
  const manage = listed.filter((page) => page.section === 'manage')
  const managing = manage.some((page) => page.key === current)
  const isOpen = ([page, name]: string[]) => (page === current && name === item ? 'page' : undefined)
  useEffect(() => {
    if (!managing) {
      lastRoute = location.hash || '#/'
    }
  }, [managing, current, item])
  const link = ({ key, title, icon: Icon, badge: Badge }: NavItem) => {
    const letter = letters.get(key)
    return (
      <a
        key={key}
        href={href(key)}
        aria-current={current === key ? 'page' : undefined}
        aria-keyshortcuts={letter && 'G ' + letter}
        title={letter && title + ' · G then ' + letter}
        className={sidebarItem}
      >
        <Icon aria-hidden />
        <span className="mr-auto truncate">{title}</span>
        {Badge && <Badge />}
      </a>
    )
  }
  return (
    <>
      <div className="flex h-12 shrink-0 items-center gap-0.5 pr-2.5 pl-2 md:h-11">
        <DropdownMenu>
          <DropdownMenuTrigger asChild>
            <button
              type="button"
              aria-label="Tanuki menu"
              className="mr-auto flex h-8 min-w-0 items-center gap-2 rounded-lg px-2 text-sm font-semibold transition-colors outline-none hover:bg-sidebar-accent/60 focus-visible:ring-2 focus-visible:ring-ring data-[state=open]:bg-sidebar-accent"
            >
              <img src={mark} alt="" width={20} height={20} />
              <span className="font-display text-base font-bold">Tanuki</span>
              <ChevronDown aria-hidden className="size-3 text-muted-foreground" />
            </button>
          </DropdownMenuTrigger>
          <DropdownMenuContent align="start" className="w-60">
            <div className="mb-1 border-b px-2.5 pt-1.5 pb-2.5">
              <p className="truncate text-sm font-medium" title={user.email}>
                {user.email}
              </p>
              <small>{user.admin ? 'Administrator' : 'Member'}</small>
            </div>
            <DropdownMenuItem onSelect={onAppearance}>
              <Palette />
              Appearance…
            </DropdownMenuItem>
            <DropdownMenuItem onSelect={() => void client.invalidateQueries()}>
              <RefreshCw />
              Refresh workspace
            </DropdownMenuItem>
            {(hasToken() || logoutPath) && (
              <DropdownMenuItem onSelect={() => void signOut(logoutPath)}>
                <LogOut />
                Sign out
              </DropdownMenuItem>
            )}
          </DropdownMenuContent>
        </DropdownMenu>
        <ExtensionSlot name="dashboard.header" context={{ workspace }} />
        <Button
          variant="ghost"
          size="icon-sm"
          title={'Search · ' + modifier + ' K'}
          aria-label={'Search and jump to… ' + modifier + ' K'}
          aria-haspopup="dialog"
          aria-keyshortcuts="Meta+k Control+k"
          onClick={onSearch}
        >
          <Search className="size-4" />
        </Button>
      </div>
      {managing ? (
        <nav aria-label="Settings" className="min-h-0 flex-1 overflow-y-auto px-2 pb-4">
          <a href={lastRoute} className={sidebarItem + ' mb-3'}>
            <ArrowLeft aria-hidden />
            Settings
          </a>
          <div className="grid gap-px">{manage.map(link)}</div>
        </nav>
      ) : (
        <>
          <nav aria-label="Workspace" className="min-h-0 flex-1 overflow-y-auto px-2 pb-4">
            <div className="grid gap-px">{work.map(link)}</div>
            <Section
              name="Bots"
              action={
                <Button
                  asChild
                  variant="ghost"
                  size="icon-xs"
                  className="ml-auto size-5 opacity-0 group-hover/section:opacity-100 focus-visible:opacity-100 pointer-coarse:opacity-100"
                >
                  <a href={href('bots', 'new', 'create')} aria-label="New bot" title="New bot">
                    <Plus />
                  </a>
                </Button>
              }
            >
              {workspace.bots.map((bot) => (
                <Conversation
                  key={bot.id}
                  name={bot.display_name}
                  path={paths.bot(bot.name)}
                  settings={['bots', bot.name]}
                  current={isOpen(paths.bot(bot.name))}
                >
                  <Portrait bot={bot} size={18} />
                </Conversation>
              ))}
            </Section>
            {!!teams.data?.length && (
              <Section name="Teams">
                {teams.data.map((team) => (
                  <Conversation
                    key={team.name}
                    name={team.name}
                    path={paths.team(team.name)}
                    settings={['teams', team.name]}
                    current={isOpen(paths.team(team.name))}
                  >
                    <UsersRound aria-hidden />
                  </Conversation>
                ))}
              </Section>
            )}
          </nav>
          {manage[0] && (
            <div className="shrink-0 px-2 py-2">
              <a href={href(manage[0].key)} className={sidebarItem}>
                <Settings aria-hidden />
                Settings
              </a>
            </div>
          )}
        </>
      )}
    </>
  )
}
