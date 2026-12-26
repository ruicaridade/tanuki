import type { ReactNode } from 'react'
import { ChevronRight, PanelLeft } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { cn } from '@/lib/utils'
import type { Layout } from './extensions/types'
import {
  headerLayout,
  mainLayout,
  pageLayout,
  panelLayout,
  shellLayout,
  titled,
  toolbarLayout,
} from './layout'
import { href } from './navigation'
import { PageHeaderProvider } from './ui/PageHeader'

type Props = {
  sidebar: ReactNode
  page: { key: string; title: string }
  layout?: Layout
  nested: boolean
  openMenu?: () => void
  children: ReactNode
}

export const Frame = ({ sidebar, page, layout, nested, openMenu, children }: Props) => (
  <PageHeaderProvider>
    {(register) => (
      <div className={shellLayout}>
        {sidebar}
        <div className={panelLayout}>
          <header className={cn(headerLayout(layout), 'group/header')}>
            <Button
              variant="ghost"
              size="icon"
              className="md:hidden"
              aria-label="Open menu"
              aria-haspopup="dialog"
              onClick={openMenu}
            >
              <PanelLeft />
            </Button>
            <h1 className="shrink-0 font-medium">
              {nested ? (
                <a
                  href={href(page.key)}
                  className="rounded-md transition-colors group-has-[[data-crumb]:not(:empty)]/header:text-muted-foreground hover:text-foreground!"
                >
                  {page.title}
                </a>
              ) : (
                page.title
              )}
            </h1>
            <div
              ref={register('crumb')}
              data-crumb
              className="peer/crumb order-2 flex min-w-0 items-center gap-2 font-medium empty:hidden"
            />
            <ChevronRight
              aria-hidden
              className="order-1 size-3.5 shrink-0 text-muted-foreground/60 peer-empty/crumb:hidden"
            />
            <div
              ref={register('actions')}
              className="order-3 ml-auto flex shrink-0 items-center gap-1.5"
            />
          </header>
          <div ref={register('toolbar')} className={titled(layout) ? toolbarLayout : 'hidden'} />
          <main key={page.key} id="main" tabIndex={-1} className={mainLayout(layout)}>
            <div className={pageLayout(layout)}>{children}</div>
          </main>
        </div>
      </div>
    )}
  </PageHeaderProvider>
)
