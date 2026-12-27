import { useState } from 'react'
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
import { Den } from './Den'
import type { Drafts } from './Bots'

const roles = Object.entries({ all: 'All access', ...accessLevels })

export type BotFilter = { search: string; role: string }
type Props = {
  workspace: Workspace
  drafts: Drafts
  filter: BotFilter
  onFilter: (filter: BotFilter) => void
}
export const BotList = ({ workspace, drafts, filter: { search, role }, onFilter }: Props) => {
  const [hovered, setHovered] = useState<string>()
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
          onChange={(event) => onFilter({ search: event.target.value, role })}
        />
        <DropdownMenu>
          <DropdownMenuTrigger asChild>
            <Button variant="ghost" size="sm" aria-label="Filter by access">
              <ListFilter />
              Filter
            </Button>
          </DropdownMenuTrigger>
          <DropdownMenuContent align="start" className="w-44" aria-label="Filter by access">
            <DropdownMenuRadioGroup
              value={role}
              onValueChange={(next) => onFilter({ search, role: next })}
            >
              {roles.map(([value, title]) => (
                <DropdownMenuRadioItem key={value} value={value}>
                  {title}
                </DropdownMenuRadioItem>
              ))}
            </DropdownMenuRadioGroup>
          </DropdownMenuContent>
        </DropdownMenu>
        {role !== 'all' && (
          <Button size="sm" variant="outline" onClick={() => onFilter({ search, role: 'all' })}>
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
                  onFilter({ search: '', role: 'all' })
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
