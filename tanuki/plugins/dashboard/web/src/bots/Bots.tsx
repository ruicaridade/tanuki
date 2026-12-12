import { useState } from 'react'
import { ChevronRight, Plus, Search, SlidersHorizontal } from 'lucide-react'
import { Level, modelName, type Workspace } from '../api'
import { href } from '../navigation'
import { Button } from '../ui/Button'
import { Notice } from '../ui/Notice'
import { Portrait } from '../ui/Portrait'
import { BotPanel } from './BotPanel'
import type { ProfileDraft } from './Profile'
const roles = { [Level.Use]: 'Can use', [Level.Edit]: 'Editor', [Level.Owner]: 'Owner' }
type Props = { workspace: Workspace; item?: string; action?: string }
export const Bots = ({ workspace, item, action }: Props) => {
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
  const active = creating
    ? undefined
    : item
      ? workspace.bots.find((bot) => bot.name === item)
      : (workspace.bots.find((bot) => !bot.builtin) ?? workspace.bots[0])
  const draftKey = active?.id ?? 'create'
  return (
    <div className={'split ' + (creating || item ? 'show-detail' : '')}>
      <section className="directory" aria-label="Bot directory">
        <div className="directory-header">
          <div className="flex items-center justify-between gap-2">
            <h1>Your bots</h1>
            <Button size="sm" asChild>
              <a href={href('bots', 'new', 'create')}>
                <Plus />
                New bot
              </a>
            </Button>
          </div>
          <div className="flex gap-2">
            <div className="search">
              <Search size={16} aria-hidden />
              <input
                type="search"
                aria-label="Search bots"
                placeholder="Search bots…"
                value={search}
                onChange={(e) => setSearch(e.target.value)}
              />
            </div>
            <label
              className={'filter-button ' + (role === 'all' ? '' : 'filtered')}
              title="Filter by access"
            >
              <SlidersHorizontal size={16} aria-hidden />
              <select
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
              </select>
            </label>
          </div>
        </div>
        <div className="directory-list">
          {bots.map((bot) => (
            <a
              key={bot.id}
              className="directory-item"
              href={href('bots', bot.name)}
              aria-current={active === bot ? 'page' : undefined}
            >
              <Portrait bot={bot} size={42} />
              <div className="min-w-0 flex-1">
                <strong>{bot.display_name}</strong>
                <small>@{bot.name}</small>
              </div>
              {drafts[bot.id] ? (
                <span className="size-2 rounded-full bg-primary" title="Unsaved changes">
                  <span className="sr-only">Unsaved changes</span>
                </span>
              ) : (
                <ChevronRight size={15} aria-hidden />
              )}
            </a>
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
        </div>
      </section>
      <section className="detail" key={draftKey} aria-label="Bot settings">
        <BotPanel
          bot={active}
          workspace={workspace}
          action={creating ? 'create' : (action ?? 'profile')}
          draft={drafts[draftKey]}
          onChange={(draft) => setDrafts((existing) => ({ ...existing, [draftKey]: draft }))}
        />
      </section>
    </div>
  )
}
