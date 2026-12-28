import { lazy, Suspense, useCallback, useEffect, useMemo, useState } from 'react'
import { useIsFetching } from '@tanstack/react-query'
import { Slot } from '@/extensions/Slot'
import type { Workspace } from './api'
import { extensionsFor, pagesFor, resolvePage } from './extensions/registry'
import { Frame } from './Frame'
import { sidebarLayout } from './layout'
import { go, useRoute } from './navigation'
import { pageLetters, useShortcuts } from './shortcuts'
import { besidePage, sidebar } from './sidebarPanel'

const loadMenu = async () => {
  const [menu] = await Promise.all([import('./MobileMenu'), sidebar.preload()])
  return { default: menu.MobileMenu }
}
const loadJump = () => import('./Jump').then((m) => ({ default: m.Jump }))
const Appearance = lazy(() => import('./Appearance').then((m) => ({ default: m.Appearance })))
const Jump = lazy(loadJump)
const MobileMenu = lazy(loadMenu)

const preloadDelay = 1000

export const Shell = ({ workspace }: { workspace: Workspace }) => {
  const routes = useMemo(() => pagesFor(workspace), [workspace])
  const letters = useMemo(() => pageLetters(routes.filter((page) => !page.conversations)), [routes])
  const extensions = extensionsFor(workspace)
  const [page, item, action] = useRoute()
  const { page: current, props, layout } = resolvePage(routes, page, { item, action })
  const { component: Content, skeleton: Skeleton } = current
  const wide = besidePage.useMatches()
  const fetching = useIsFetching() > 0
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
  useEffect(() => {
    if (fetching) {
      return
    }
    const delay = setTimeout(() => {
      void loadJump()
      void loadMenu().catch(() => undefined)
      for (const route of routes) {
        void route.preload?.().catch(() => undefined)
      }
    }, preloadDelay)
    return () => clearTimeout(delay)
  }, [routes, fetching])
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

  const navigation = (
    <sidebar.component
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
        sidebar={
          wide && (
            <div className={sidebarLayout}>
              <Suspense fallback={null}>{navigation}</Suspense>
            </div>
          )
        }
      >
        <Slot
          key={current.key}
          name={current.title}
          fallback={Skeleton ? <Skeleton {...props} /> : null}
        >
          <Content workspace={workspace} {...props} />
        </Slot>
      </Frame>
      <Suspense fallback={null}>
        {menu && !wide && <MobileMenu onClose={() => setMenu(false)}>{navigation}</MobileMenu>}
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
