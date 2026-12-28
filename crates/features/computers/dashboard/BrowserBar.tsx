import { useState } from 'react'
import { ArrowLeft, ArrowRight, LoaderCircle, RotateCw, X } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { cn } from '@/lib/utils'
import type { BrowserView, Screen } from './view'

const complete = (address: string) => (/^https?:\/\//i.test(address) ? address : 'https://' + address)

export const BrowserBar = ({
  view,
  screen,
  controlling,
}: {
  view: BrowserView
  screen: Screen
  controlling: boolean
}) => {
  const [draft, setDraft] = useState<string>()
  const address = screen.tabs.find((tab) => tab.active)?.address ?? ''
  const buttons = [
    ['back', 'Back', ArrowLeft],
    ['forward', 'Forward', ArrowRight],
    ['reload', 'Reload', RotateCw],
  ] as const

  return (
    <div className="grid gap-2">
      {screen.tabs.length > 1 && (
        <ul className="flex gap-1 overflow-x-auto pb-1">
          {screen.tabs.map((tab) => (
            <li
              key={tab.id}
              className={cn(
                'flex max-w-48 min-w-0 shrink-0 items-center rounded-md border text-xs',
                tab.active ? 'bg-accent' : 'text-muted-foreground',
              )}
            >
              <button
                type="button"
                disabled={!controlling}
                className="min-w-0 truncate px-2.5 py-1.5"
                onClick={() => view.send({ kind: 'tab', tab: tab.id, close: false })}
              >
                {tab.title || tab.address}
              </button>
              {controlling && (
                <button
                  type="button"
                  aria-label={'Close ' + (tab.title || tab.address)}
                  className="px-1.5 py-1.5"
                  onClick={() => view.send({ kind: 'tab', tab: tab.id, close: true })}
                >
                  <X className="size-3.5" />
                </button>
              )}
            </li>
          ))}
        </ul>
      )}
      <form
        className="flex items-center gap-1"
        onSubmit={(event) => {
          event.preventDefault()
          if (draft?.trim()) {
            view.send({ kind: 'open', address: complete(draft.trim()) })
          }
          setDraft(undefined)
        }}
      >
        {controlling &&
          buttons.map(([to, title, Icon]) => (
            <Button
              key={to}
              type="button"
              size="icon-sm"
              variant="ghost"
              aria-label={title}
              onClick={() => view.send({ kind: 'go', to })}
            >
              <Icon />
            </Button>
          ))}
        <div className="relative min-w-0 flex-1">
          <Input
            aria-label="Address"
            readOnly={!controlling}
            value={draft ?? address}
            inputMode="url"
            autoCapitalize="off"
            autoCorrect="off"
            spellCheck={false}
            className="truncate pr-9"
            onChange={(event) => setDraft(event.target.value)}
            onBlur={() => setDraft(undefined)}
          />
          {screen.loading && (
            <LoaderCircle
              className="absolute top-2.5 right-3 size-4 animate-spin text-muted-foreground"
              aria-label="Loading"
            />
          )}
        </div>
      </form>
    </div>
  )
}
