import { Slot } from '@/extensions/Slot'
import { lazy, Suspense, useEffect, useState } from 'react'
import { Search } from 'lucide-react'
import { extensionsFor, pagesFor, resolvePage } from './extensions/registry'
import { Avatar, AvatarFallback } from '@/components/ui/avatar'
import type { Workspace } from './api'
import { href, useRoute } from './navigation'
import { Button } from '@/components/ui/button'
import { shellLayout, brandLayout, mainLayout, pageLayout } from './layout'
import mark from './mark.svg'
const Appearance = lazy(() => import('./Appearance').then((m) => ({ default: m.Appearance })))
const Jump = lazy(() => import('./Jump').then((m) => ({ default: m.Jump })))
export const Shell = ({ workspace }: { workspace: Workspace }) => {
  const routes = pagesFor(workspace)
  const extensions = extensionsFor(workspace)
  const [page, item, action] = useRoute()
  const { page: current, props, layout } = resolvePage(routes, page, { item, action })
  const { component: Content, skeleton: Skeleton } = current
  const crowded = routes.length > 5
  const [appearance, setAppearance] = useState(false)
  const [search, setSearch] = useState(false)
  const username = workspace.user.email.split('@')[0] ?? workspace.user.email
  const initials = username.slice(0, 2).toUpperCase()
  const modifier = navigator.platform.includes('Mac') ? '⌘' : 'Ctrl'

  useEffect(() => {
    document.title = current.title + ' · Tanuki'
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
    <div className={shellLayout}>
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

      <a href={href('bots')} className={brandLayout} aria-label="Tanuki home">
        <img src={mark} alt="" width={36} height={36} /> Tanuki
      </a>
      {extensions.flatMap((entry) =>
        entry.styles.map((href) => <link key={href} rel="stylesheet" href={href} />),
      )}
      <nav
        aria-label="Workspace"
        className="z-10 col-span-full row-start-3 flex min-w-0 overflow-x-auto justify-evenly border-t bg-card pb-[env(safe-area-inset-bottom)] md:col-span-1 md:col-start-2 md:row-start-1 md:justify-start md:gap-3 md:border-b md:border-t-0 md:pb-0 lg:gap-4 xl:gap-8"
      >
        {routes.map(({ key, title, icon: Icon }) => (
          <a
            key={key}
            title={title}
            href={href(key)}
            aria-current={current.key === key ? 'page' : undefined}
            className="relative flex min-h-15 min-w-fit px-1 flex-1 flex-col items-center justify-center gap-1 text-[0.6875rem] font-medium text-muted-foreground transition-colors hover:text-foreground aria-[current]:text-foreground aria-[current]:after:absolute aria-[current]:after:inset-x-0 aria-[current]:after:bottom-0 aria-[current]:after:h-0.5 aria-[current]:after:bg-primary md:flex-none md:flex-row md:gap-1 md:text-xs lg:gap-2 lg:text-sm [&[aria-current]_svg]:text-primary"
          >
            <Icon
              className={crowded ? 'size-5 md:max-lg:hidden lg:size-4.5' : 'size-5 md:size-4.5'}
              aria-hidden
            />
            <span className={crowded ? 'max-[360px]:sr-only' : undefined}>{title}</span>
          </a>
        ))}
      </nav>
      <div className="col-start-2 col-end-4 row-start-1 flex items-center justify-end gap-1 border-b bg-card pr-4 md:col-start-3 md:gap-3 md:pr-6">
        <Button
          variant="ghost"
          size="icon"
          title="Quick search"
          aria-label={'Jump to… ' + modifier + ' K'}
          aria-haspopup="dialog"
          aria-keyshortcuts="Meta+k Control+k"
          className="text-muted-foreground lg:h-8 lg:w-44 lg:justify-start lg:border lg:bg-sidebar lg:px-2.5 lg:text-xs"
          onClick={() => setSearch(true)}
        >
          <Search />
          <span className="hidden lg:inline">Jump to…</span>
          <kbd className="ml-auto hidden rounded border bg-card px-1 font-sans text-[11px] lg:inline">
            {modifier} K
          </kbd>
        </Button>
        {extensions.map(
          ({ name, extension: { header: Header } }) =>
            Header && (
              <Slot name={name} key={name} fallback={null}>
                <Header workspace={workspace} />
              </Slot>
            ),
        )}
        <Button
          variant="ghost"
          size="icon"
          title="Account and appearance"
          aria-haspopup="dialog"
          aria-label={'Account and appearance, ' + initials}
          className="rounded-full"
          onClick={() => setAppearance(true)}
        >
          <Avatar aria-hidden>
            <AvatarFallback className="bg-foreground text-xs font-semibold text-background">
              {initials}
            </AvatarFallback>
          </Avatar>
        </Button>
      </div>
      <Suspense fallback={null}>
        {appearance && <Appearance workspace={workspace} onClose={() => setAppearance(false)} />}
        {search && <Jump workspace={workspace} routes={routes} onClose={() => setSearch(false)} />}
      </Suspense>
      <main key={current.key} id="main" tabIndex={-1} className={mainLayout(layout)}>
        <div className={pageLayout(layout)}>
          <Slot
            key={current.key}
            name={current.title}
            fallback={Skeleton ? <Skeleton {...props} /> : null}
          >
            <Content workspace={workspace} {...props} />
          </Slot>
        </div>
      </main>
    </div>
  )
}
