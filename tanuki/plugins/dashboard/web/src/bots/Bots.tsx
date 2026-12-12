import {
  SplitView,
  Directory,
  DirectoryHeader,
  DirectoryList,
  DirectoryItem,
  Detail,
} from '@/ui/Directory'
import { NativeSelect } from '@/components/ui/native-select'
import { Label } from '@/components/ui/label'
import { SearchInput } from '@/ui/SearchInput'
import { lazy, Suspense, useState } from 'react'
import { ChevronRight, Plus, SlidersHorizontal, X } from 'lucide-react'
import { Level, modelName, type Workspace } from '../api'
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
const roles = { [Level.Use]: 'Can use', [Level.Edit]: 'Editor', [Level.Owner]: 'Owner' }
type Props = { workspace: Workspace; item?: string; action?: string }
export const Bots = ({ workspace, item, action }: Props) => {
  const sideBySide = useWideLayout()
  const [search, setSearch] = useState('')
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
            <Label
              className={
                'relative size-9 shrink-0 cursor-pointer place-items-center rounded-md border border-input shadow-xs focus-within:ring-2 focus-within:ring-ring ' +
                (role === 'all' ? 'bg-card text-muted-foreground' : 'bg-accent text-primary')
              }
              title="Filter by access"
            >
              <SlidersHorizontal size={16} aria-hidden />
              <NativeSelect
                wrapperClassName="absolute inset-0 size-full opacity-0"
                className="size-full"
                aria-label="Filter by access"
                value={role}
                onChange={(e) => setRole(e.target.value)}
              >
                <option value="all">All access</option>
                {Object.entries(roles).map(([value, title]) => (
                  <option key={value} value={value}>
                    {title}
                  </option>
                ))}
              </NativeSelect>
            </Label>
          </div>
          {role !== 'all' && (
            <Button className="w-fit" size="xs" variant="secondary" onClick={() => setRole('all')}>
              {Object.entries(roles).find(([key]) => key === role)?.[1]} <X />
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
      <Detail key={draftKey} aria-label="Bot settings">
        {(creating || item || sideBySide) && (
          <Suspense fallback={<Notice loading />}>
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
