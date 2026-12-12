import { useState, lazy, Suspense } from 'react'
import {
  ArrowUpRight,
  LayoutGrid,
  List,
  MessageCircle,
  Plus,
  Search,
  SlidersHorizontal,
} from 'lucide-react'
import { editable, Level, modelName, type Workspace } from '../api'
import { href } from '../navigation'
import { Button } from '../ui/Button'
import { Notice } from '../ui/Notice'
import { Portrait } from '../ui/Portrait'
const BotPanel = lazy(() => import('./BotPanel').then((m) => ({ default: m.BotPanel })))
const roles = { [Level.Use]: 'Can use', [Level.Edit]: 'Editor', [Level.Owner]: 'Owner' }
type Props = { workspace: Workspace; item?: string; action?: string }
export const Bots = ({ workspace, item, action }: Props) => {
  const [search, setSearch] = useState('')
  const [list, setList] = useState(false)
  const [role, setRole] = useState('all')
  const bots = workspace.bots.filter(
    (bot) =>
      (role === 'all' || bot.level === role) &&
      [bot.name, bot.display_name, bot.description, modelName(workspace, bot)]
        .join(' ')
        .toLowerCase()
        .includes(search.toLowerCase().trim()),
  )
  const active = workspace.bots.find((bot) => bot.name === item)
  return (
    <>
      <section className="hero landscape">
        <div className="relative">
          <h1>Your bots</h1>
          <p>
            {workspace.bots.length
              ? workspace.plugins.includes('memory')
                ? 'Manage your assistants, their skills and memories.'
                : 'Manage your assistants and their skills.'
              : 'Create your first assistant and give it a job.'}
          </p>
          <Button asChild>
            <a href={href('bots', 'new', 'create')}>
              <Plus />
              New bot
            </a>
          </Button>
        </div>
      </section>
      <div className="toolbar">
        <div className="search">
          <Search size={17} aria-hidden />
          <input
            type="search"
            placeholder="Search bots…"
            aria-label="Search bots"
            value={search}
            onChange={(e) => setSearch(e.target.value)}
          />
        </div>
        <div className="ml-auto flex gap-3 items-center">
          <label className="selector">
            <SlidersHorizontal size={16} aria-hidden />
            <select aria-label="Filter by access" value={role} onChange={(e) => setRole(e.target.value)}>
              <option value="all">All access</option>
              {Object.entries(roles).map(([id, title]) => (
                <option key={id} value={id}>
                  {title}
                </option>
              ))}
            </select>
          </label>
          <div className="segmented hidden sm:flex">
            {[LayoutGrid, List].map((Icon, index) => (
              <button
                key={index}
                aria-label={index ? 'List view' : 'Grid view'}
                aria-pressed={list === (index === 1)}
                onClick={() => setList(index === 1)}
              >
                <Icon size={16} />
              </button>
            ))}
          </div>
        </div>
      </div>
      <div className={list ? 'bot-list' : 'bot-grid'}>
        {bots.map((bot) => (
          <article key={bot.id} className="bot-card group">
            <div className="flex gap-3 items-center min-w-0">
              <Portrait bot={bot} size={52} />
              <div className="min-w-0">
                <h2 className="truncate">
                  <a className="stretched" href={href('bots', bot.name)}>
                    {bot.display_name}
                  </a>
                </h2>
                <p className="text-muted-foreground text-xs truncate mt-0.5">@{bot.name}</p>
              </div>
              <ArrowUpRight
                className="ml-auto text-muted-foreground group-hover:text-primary shrink-0"
                size={17}
                aria-hidden
              />
            </div>
            <p className="description">{bot.description}</p>
            <div className="bot-meta">
              <span className="tag truncate">{modelName(workspace, bot)}</span>
              <span className="text-xs text-muted-foreground">
                {bot.builtin ? 'Built-in' : roles[bot.level]}
              </span>
            </div>
            <div className="bot-actions">
              <Button asChild variant="ghost" size="sm">
                <a href={href('bots', bot.name, 'chat')}>
                  <MessageCircle />
                  Chat
                </a>
              </Button>
              <Button asChild variant="ghost" size="sm">
                <a href={href('bots', bot.name)}>
                  {editable(bot) && !bot.builtin ? 'Manage' : 'View profile'}
                  <ArrowUpRight />
                </a>
              </Button>
            </div>
          </article>
        ))}
      </div>
      {!bots.length && (
        <Notice>
          {workspace.bots.length ? 'No bots match your filters.' : 'Your bots will appear here.'}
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
      {item && (
        <Suspense fallback={<Notice loading />}>
          <BotPanel
            key={item + action}
            bot={action === 'create' ? undefined : active}
            workspace={workspace}
            action={action ?? 'profile'}
          />
        </Suspense>
      )}
    </>
  )
}
