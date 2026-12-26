import { lazy, Suspense, useCallback, useEffect, useMemo, useState } from 'react'
import { Dialog as Drawer } from 'radix-ui'
import { Slot } from '@/extensions/Slot'
import type { Workspace } from './api'
import { extensionsFor, pagesFor, resolvePage } from './extensions/registry'
import { Frame } from './Frame'
import { sidebarLayout } from './layout'
import { go, useRoute } from './navigation'
import { pageLetters, useShortcuts } from './shortcuts'
import { Sidebar } from './Sidebar'

const loadJump = () => import('./Jump').then((m) => ({ default: m.Jump }))
const Appearance = lazy(() => import('./Appearance').then((m) => ({ default: m.Appearance })))
const Jump = lazy(loadJump)

const whenIdle = (work: () => void) => {
  if ('requestIdleCallback' in window) {
    const handle = requestIdleCallback(work, { timeout: 3000 })
    return () => cancelIdleCallback(handle)
  }
  const handle = setTimeout(work, 800)
  return () => clearTimeout(handle)
}

export const Shell = ({ workspace }: { workspace: Workspace }) => {
  const routes = useMemo(() => pagesFor(workspace), [workspace])
  const letters = useMemo(() => pageLetters(routes), [routes])
  const extensions = extensionsFor(workspace)
  const [page, item, action] = useRoute()
  const { page: current, props, layout } = resolvePage(routes, page, { item, action })
  const { component: Content, skeleton: Skeleton } = current
  const [appearance, setAppearance] = useState(false)
  const [search, setSearch] = useState(false)
  const [menu, setMenu] = useState(false)
  const open = useCallback((key: string) => {
    if (window.dispatchEvent(new Event('tanuki:jump', { cancelable: true }))) {
      go(key)
    }
  }, [])
  useShortcuts(letters, open)

  useEffect(() => {
    document.title = current.title + ' · Tanuki'
  }, [current])
  useEffect(() => {
    const close = () => setMenu(false)
    window.addEventListener('hashchange', close)
    return () => window.removeEventListener('hashchange', close)
  }, [])
  useEffect(
    () =>
      whenIdle(() => {
        void loadJump()
        for (const route of routes) {
          void route.preload?.().catch(() => undefined)
        }
      }),
    [routes],
  )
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

  const sidebar = (
    <Sidebar
      workspace={workspace}
      routes={routes}
      current={current.key}
      item={item}
      letters={letters}
      onSearch={() => {
        setMenu(false)
        setSearch(true)
      }}
      onAppearance={() => {
        setMenu(false)
        setAppearance(true)
      }}
    />
  )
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
      {extensions.flatMap((entry) =>
        entry.styles.map((href) => <link key={href} rel="stylesheet" href={href} />),
      )}
      <Frame
        page={current}
        layout={layout}
        nested={!!item}
        openMenu={() => setMenu(true)}
        sidebar={<div className={sidebarLayout + ' max-md:hidden'}>{sidebar}</div>}
      >
        <Slot
          key={current.key}
          name={current.title}
          fallback={Skeleton ? <Skeleton {...props} /> : null}
        >
          <Content workspace={workspace} {...props} />
        </Slot>
      </Frame>
      <Drawer.Root open={menu} onOpenChange={setMenu}>
        <Drawer.Portal>
          <Drawer.Overlay className="fixed inset-0 z-40 bg-black/40 md:hidden" />
          <Drawer.Content
            aria-describedby={undefined}
            className={
              sidebarLayout +
              ' fixed inset-y-0 left-0 z-40 w-72 max-w-[85vw] border-r pt-[env(safe-area-inset-top)] pb-[env(safe-area-inset-bottom)] outline-none motion-safe:animate-in motion-safe:slide-in-from-left motion-safe:duration-150 md:hidden'
            }
          >
            <Drawer.Title className="sr-only">Menu</Drawer.Title>
            {sidebar}
          </Drawer.Content>
        </Drawer.Portal>
      </Drawer.Root>
      <Suspense fallback={null}>
        {appearance && <Appearance onClose={() => setAppearance(false)} />}
        {search && (
          <Jump
            workspace={workspace}
            routes={routes}
            letters={letters}
            onClose={() => setSearch(false)}
          />
        )}
      </Suspense>
    </>
  )
}
