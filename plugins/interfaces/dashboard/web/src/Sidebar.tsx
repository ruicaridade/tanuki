import { useState, type ReactNode } from 'react'
import { ChevronDown, LogOut, Palette, Plus, RefreshCw, Search, type LucideIcon } from 'lucide-react'
import { ExtensionSlot } from '@/extensions/ExtensionSlot'
import { Button } from '@/components/ui/button'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu'
import { client, hasToken, type Workspace } from './api'
import type { Page } from './extensions/types'
import { sidebarItem } from './layout'
import mark from './mark.svg'
import { href } from './navigation'
import { signOut } from './session'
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

type NavItem = Pick<Page, 'key' | 'title'> & { icon: LucideIcon }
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
  const work = routes.filter((page) => page.section !== 'manage')
  const manage = routes.filter((page) => page.section === 'manage')
  const link = ({ key, title, icon: Icon }: NavItem) => {
    const letter = letters.get(key)
    const nested = key === 'bots' && workspace.bots.some((bot) => bot.name === item)
    return (
      <a
        key={key}
        href={href(key)}
        aria-current={current === key && !nested ? 'page' : undefined}
        aria-keyshortcuts={letter && 'G ' + letter}
        title={letter && title + ' · G then ' + letter}
        className={sidebarItem}
      >
        <Icon aria-hidden />
        <span className="truncate">{title}</span>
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
      <nav aria-label="Workspace" className="min-h-0 flex-1 overflow-y-auto px-2 pb-4">
        <div className="grid gap-px">{work.map(link)}</div>
        {manage.length > 0 && <Section name="Manage">{manage.map(link)}</Section>}
        <Section
          name="Your bots"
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
            <a
              key={bot.id}
              href={href('bots', bot.name)}
              aria-current={current === 'bots' && item === bot.name ? 'page' : undefined}
              className={sidebarItem}
            >
              <Portrait bot={bot} size={18} />
              <span className="truncate">{bot.display_name}</span>
            </a>
          ))}
        </Section>
      </nav>
    </>
  )
}
