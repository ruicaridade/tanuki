import { lazy, Suspense, useState } from 'react'
import { ListFilter, Plus, X } from 'lucide-react'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu'
import { PageActions, PageToolbar } from '@/ui/PageHeader'
import { Row, RowGroup, RowMeta } from '@/ui/Rows'
import { SearchInput } from '@/ui/SearchInput'
import { modelName, type Bot, type Workspace } from '../api'
import { href } from '../navigation'
import { Notice } from '../ui/Notice'
import { Portrait } from '../ui/Portrait'
import { accessLevels } from './accessLevels'
import { BotSkeleton } from './BotSkeleton'
import { Den } from './Den'
import type { ProfileDraft } from './Profile'

export const loadPanel = () => import('./BotPanel').then((module) => ({ default: module.BotPanel }))
const BotPanel = lazy(loadPanel)
const [, initialPage, initialBot] = location.hash.split('/')
if (initialPage === 'bots' && initialBot) {
  void loadPanel()
}
const roles = Object.entries({ all: 'All access', ...accessLevels })

type Props = { workspace: Workspace; item?: string; action?: string }
export const Bots = ({ workspace, item, action }: Props) => {
  const [search, setSearch] = useState('')
  const [role, setRole] = useState('all')
  const [hovered, setHovered] = useState<string>()
  const [drafts, setDrafts] = useState<Record<string, ProfileDraft | undefined>>({})
  const creating = action === 'create'
  if (item || creating) {
    const active = creating ? undefined : workspace.bots.find((bot) => bot.name === item)
    const draftKey = active?.id ?? 'create'
    return (
      <Suspense fallback={<BotSkeleton action={action} />}>
        <BotPanel
          key={draftKey}
          bot={active}
          workspace={workspace}
          action={creating ? 'create' : (action ?? 'profile')}
          draft={drafts[draftKey]}
          onChange={(draft) => setDrafts((existing) => ({ ...existing, [draftKey]: draft }))}
        />
      </Suspense>
    )
  }

  const term = search.toLowerCase().trim()
  const bots = workspace.bots.filter(
    (bot) =>
      (role === 'all' || bot.level === role) &&
      [bot.name, bot.display_name, bot.description, modelName(workspace, bot)]
        .join(' ')
        .toLowerCase()
        .includes(term),
  )
  const groups: [string, Bot[]][] = [
    ['Your bots', bots.filter((bot) => !bot.builtin)],
    ['Built in', bots.filter((bot) => bot.builtin)],
  ]
  return (
    <>
      <PageActions>
        <Button size="sm" asChild>
          <a href={href('bots', 'new', 'create')}>
            <Plus />
            New bot
          </a>
        </Button>
      </PageActions>
      <PageToolbar>
        <SearchInput
          className="max-w-64"
          aria-label="Search bots"
          placeholder="Search bots…"
          value={search}
          onChange={(event) => setSearch(event.target.value)}
        />
        <DropdownMenu>
          <DropdownMenuTrigger asChild>
            <Button variant="ghost" size="sm" aria-label="Filter by access">
              <ListFilter />
              Filter
            </Button>
          </DropdownMenuTrigger>
          <DropdownMenuContent align="start" className="w-44" aria-label="Filter by access">
            <DropdownMenuRadioGroup value={role} onValueChange={setRole}>
              {roles.map(([value, title]) => (
                <DropdownMenuRadioItem key={value} value={value}>
                  {title}
                </DropdownMenuRadioItem>
              ))}
            </DropdownMenuRadioGroup>
          </DropdownMenuContent>
        </DropdownMenu>
        {role !== 'all' && (
          <Button size="sm" variant="outline" onClick={() => setRole('all')}>
            {roles.find(([key]) => key === role)?.[1]} <X />
            <span className="sr-only">Clear access filter</span>
          </Button>
        )}
      </PageToolbar>
      <div className="pb-6">
        {bots.length > 0 && (
          <div className="px-1 pt-1 md:px-2 md:pt-2">
            <Den bots={bots} active={hovered} />
          </div>
        )}
        {groups.map(
          ([title, members]) =>
            members.length > 0 && (
              <RowGroup key={title} title={title} count={members.length}>
                {members.map((bot) => (
                  <Row
                    key={bot.id}
                    href={href('bots', bot.name)}
                    onPointerEnter={() => setHovered(bot.id)}
                    onPointerLeave={() => setHovered(undefined)}
                  >
                    <Portrait bot={bot} size={24} />
                    <span className="max-w-[45%] shrink-0 truncate font-medium">{bot.display_name}</span>
                    <span className="min-w-0 flex-1 truncate text-muted-foreground">
                      {bot.description}
                    </span>
                    {drafts[bot.id] && <Badge>Unsaved</Badge>}
                    <Badge variant="secondary" className="max-lg:hidden">
                      {modelName(workspace, bot)}
                    </Badge>
                    <RowMeta className="w-12 text-right max-sm:hidden">
                      {accessLevels[bot.level]}
                    </RowMeta>
                  </Row>
                ))}
              </RowGroup>
            ),
        )}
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
      </div>
    </>
  )
}
