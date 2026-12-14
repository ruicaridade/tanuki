import { BotSkeleton } from './BotSkeleton'
import {
  SplitView,
  Directory,
  DirectoryHeader,
  DirectoryList,
  DirectoryItem,
  Detail,
} from '@/ui/Directory'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuTrigger,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
} from '@/components/ui/dropdown-menu'
import { accessLevels } from './accessLevels'
import { SearchInput } from '@/ui/SearchInput'
import { lazy, Suspense, useState } from 'react'
import { ChevronRight, Plus, SlidersHorizontal, X } from 'lucide-react'
import { modelName, type Workspace } from '../api'
import { href } from '../navigation'
import { Button } from '@/components/ui/button'
import { Notice } from '../ui/Notice'
import { Portrait } from '../ui/Portrait'
import { isWide, useWideLayout } from '@/hooks/useWideLayout'
import type { ProfileDraft } from './Profile'
const loadPanel = () => import('./BotPanel').then((module) => ({ default: module.BotPanel }))
const BotPanel = lazy(loadPanel)
const [, initialPage, initialBot] = location.hash.split('/')
if ((!initialPage || initialPage === 'bots') && (initialBot || isWide())) {
  void loadPanel()
}
const roles = Object.entries({ all: 'All access', ...accessLevels })
type Props = { workspace: Workspace; item?: string; action?: string }
export const Bots = ({ workspace, item, action }: Props) => {
  const sideBySide = useWideLayout()
  const [search, setSearch] = useState('')
  const [filterOpen, setFilterOpen] = useState(false)
  const [role, setRole] = useState('all')
  const [drafts, setDrafts] = useState<Record<string, ProfileDraft | undefined>>({})
  const bots = workspace.bots.filter(
    (bot) =>
      (role === 'all' || bot.level === role) &&
      [bot.name, bot.display_name, bot.description, modelName(workspace, bot)]
        .join(' ')
        .toLowerCase()
        .includes(search.toLowerCase().trim()),
  )
  const creating = action === 'create' || !workspace.bots.length
  const active =
    creating || (!item && !sideBySide)
      ? undefined
      : item
        ? workspace.bots.find((bot) => bot.name === item)
        : (workspace.bots.find((bot) => !bot.builtin) ?? workspace.bots[0])
  const draftKey = active?.id ?? 'create'
  return (
    <SplitView showDetail={Boolean(creating || item)}>
      <Directory aria-label="Bot directory">
        <DirectoryHeader>
          <div className="flex items-center justify-between gap-2">
            <h1>
              Bots{' '}
              <span className="ml-1 align-middle text-sm font-medium text-muted-foreground">
                {workspace.bots.length}
              </span>
            </h1>
            <Button size="sm" asChild>
              <a href={href('bots', 'new', 'create')}>
                <Plus />
                New bot
              </a>
            </Button>
          </div>
          <div className="flex gap-2">
            <SearchInput
              aria-label="Search bots"
              placeholder="Search bots…"
              value={search}
              onChange={(e) => setSearch(e.target.value)}
            />
            <DropdownMenu open={filterOpen} onOpenChange={setFilterOpen}>
              <DropdownMenuTrigger asChild>
                <Button
                  variant="outline"
                  size="icon"
                  aria-label="Filter by access"
                  title="Filter by access"
                  className="border-input text-muted-foreground data-[state=open]:bg-accent data-[state=open]:text-primary data-[filtered=true]:bg-accent data-[filtered=true]:text-primary"
                  data-filtered={role !== 'all'}
                  onContextMenu={(event) => {
                    event.preventDefault()
                    setFilterOpen(true)
                  }}
                >
                  <SlidersHorizontal aria-hidden />
                </Button>
              </DropdownMenuTrigger>
              <DropdownMenuContent
                align="end"
                sideOffset={6}
                className="w-44 rounded-lg"
                aria-label="Filter by access"
              >
                <DropdownMenuRadioGroup value={role} onValueChange={setRole}>
                  {roles.map(([value, title]) => (
                    <DropdownMenuRadioItem
                      key={value}
                      value={value}
                      className="cursor-pointer rounded-md py-2 data-[state=checked]:font-medium [&_svg]:text-primary"
                    >
                      {title}
                    </DropdownMenuRadioItem>
                  ))}
                </DropdownMenuRadioGroup>
              </DropdownMenuContent>
            </DropdownMenu>
          </div>
          {role !== 'all' && (
            <Button className="w-fit" size="xs" variant="secondary" onClick={() => setRole('all')}>
              {roles.find(([key]) => key === role)?.[1]} <X />
              <span className="sr-only">Clear access filter</span>
            </Button>
          )}
        </DirectoryHeader>
        <DirectoryList>
          {bots.map((bot) => (
            <DirectoryItem
              key={bot.id}
              href={href('bots', bot.name)}
              aria-current={active === bot ? 'page' : undefined}
            >
              <Portrait bot={bot} size={42} />
              <div className="min-w-0 flex-1">
                <strong>{bot.display_name}</strong>
                <small>{bot.description || '@' + bot.name}</small>
              </div>
              {drafts[bot.id] ? (
                <span className="size-2 rounded-full bg-primary" title="Unsaved changes">
                  <span className="sr-only">Unsaved changes</span>
                </span>
              ) : (
                <ChevronRight
                  className="text-muted-foreground min-[900px]:opacity-0 group-hover/item:opacity-100 group-aria-[current=page]/item:text-primary group-aria-[current=page]/item:opacity-100"
                  size={15}
                  aria-hidden
                />
              )}
            </DirectoryItem>
          ))}
          {!bots.length && (
            <Notice>
              {workspace.bots.length ? 'No matching bots.' : 'Create your first bot to get started.'}
              {!!workspace.bots.length && (
                <Button
                  variant="outline"
                  onClick={() => {
                    setSearch('')
                    setRole('all')
                  }}
                >
                  Clear filters
                </Button>
              )}
            </Notice>
          )}
        </DirectoryList>
      </Directory>
      <Detail key={draftKey} className="[scrollbar-gutter:stable]" aria-label="Bot settings">
        {(creating || item || sideBySide) && (
          <Suspense fallback={<BotSkeleton action={action} />}>
            <BotPanel
              bot={active}
              workspace={workspace}
              action={creating ? 'create' : (action ?? 'profile')}
              draft={drafts[draftKey]}
              onChange={(draft) => setDrafts((existing) => ({ ...existing, [draftKey]: draft }))}
            />
          </Suspense>
        )}
      </Detail>
    </SplitView>
  )
}
