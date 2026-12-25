import { useEffect, useRef, useState, useSyncExternalStore } from 'react'
import { Eye, Hand, Keyboard, Undo2 } from 'lucide-react'
import { client, type Bot } from '@/api'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Notice } from '@/ui/Notice'
import { states, useBrowser } from './api'
import { BrowserBar } from './BrowserBar'
import { BrowserScreen } from './BrowserScreen'
import { BrowserView, type Ending } from './view'
import { Warning } from './Warning'

const endings: Record<Ending, string> = {
  closed: 'The connection was closed.',
  refused: "You can't watch this browser any more.",
  unavailable: "The computer couldn't start in time.",
  time_up: 'You have been watching for an hour.',
  lost: 'The connection to the browser was lost.',
}
const clamp = (value: number, least: number, most: number) =>
  Math.round(Math.min(Math.max(value, least), most))

export const BrowserPanel = ({ bot }: { bot: Bot }) => {
  const [view] = useState(() => new BrowserView(bot))
  const shown = useSyncExternalStore(view.subscribe, view.read)
  const frame = useRef<HTMLDivElement>(null)
  const buttons = useRef<HTMLDivElement>(null)
  const keyboard = useRef<HTMLTextAreaElement>(null)
  const detail = useBrowser(bot)
  const controlling = shown.holder === 'you'
  const active = shown.phase === 'connecting' || shown.phase === 'live'
  const help = detail.data?.help ?? []

  useEffect(() => () => view.stop(), [view])

  useEffect(() => {
    let paused = false
    const change = () => {
      const { phase, holder } = view.read()
      if (document.hidden && holder !== 'you' && (phase === 'live' || phase === 'connecting')) {
        paused = true
        view.stop()
      } else if (!document.hidden && paused) {
        paused = false
        view.start()
      }
    }
    document.addEventListener('visibilitychange', change)
    return () => document.removeEventListener('visibilitychange', change)
  }, [view])

  useEffect(() => {
    if (controlling) {
      buttons.current?.scrollIntoView({ block: 'start' })
      if (!matchMedia('(pointer: coarse)').matches) {
        keyboard.current?.focus({ preventScroll: true })
      }
    }
  }, [controlling, shown.screen?.height])

  const take = () => {
    const width = clamp(frame.current?.clientWidth ?? 1280, 240, 1920)
    view.take(width, clamp(window.innerHeight * 0.65, 320, Math.max(width * 1.6, 320)))
  }
  const giveBack = () => {
    view.giveBack()
    void client.invalidateQueries({ queryKey: ['computers', bot.name, 'browser'] })
  }

  useEffect(() => {
    if (!controlling || !frame.current) {
      return
    }
    let width = frame.current.clientWidth
    let pause: number
    const observer = new ResizeObserver(([entry]) => {
      const next = entry?.contentRect.width ?? width
      if (Math.abs(next - width) > 8) {
        width = next
        clearTimeout(pause)
        pause = window.setTimeout(take, 300)
      }
    })
    observer.observe(frame.current)
    return () => {
      clearTimeout(pause)
      observer.disconnect()
    }
  })

  return (
    <section className="grid gap-4 border-t pt-6">
      <div className="flex flex-wrap items-center gap-3">
        <h3 className="font-semibold">Browser</h3>
        {controlling ? (
          <Badge>You have control</Badge>
        ) : shown.holder === 'someone_else' || detail.data?.controlled ? (
          <Badge variant="secondary">Someone has control</Badge>
        ) : (
          shown.phase === 'live' && <Badge variant="secondary">Watching</Badge>
        )}
      </div>
      <p className="text-sm leading-relaxed text-muted-foreground">
        Watch what {bot.display_name} does in its browser, or take control, for example to sign in to a
        site. It can&apos;t use the browser until you hand it back, and it stays signed in afterwards.
      </p>
      {help.map((asked) => (
        <Warning key={asked.id}>
          <strong className="font-medium">{bot.display_name} is waiting for you.</strong> {asked.reason}
        </Warning>
      ))}
      <Warning>
        Whoever can use {bot.display_name} can make it act with the accounts you sign in to here. It
        isn&apos;t shown the passwords you type, but it sees every page you leave open.
      </Warning>
      <div ref={buttons} className="flex scroll-mt-4 flex-wrap gap-2">
        {controlling ? (
          <>
            <Button onClick={giveBack}>
              <Undo2 />
              Hand back
            </Button>
            <Button
              variant="outline"
              className="pointer-fine:hidden"
              onClick={() => keyboard.current?.focus({ preventScroll: true })}
            >
              <Keyboard />
              Keyboard
            </Button>
          </>
        ) : (
          <>
            <Button
              variant={help.length || active ? 'default' : 'outline'}
              disabled={shown.phase === 'connecting' || shown.holder === 'someone_else'}
              onClick={take}
            >
              <Hand />
              Take control
            </Button>
            {active ? (
              <Button variant="ghost" onClick={view.stop}>
                Stop watching
              </Button>
            ) : (
              <Button variant={help.length ? 'outline' : 'default'} onClick={view.start}>
                <Eye />
                {shown.ending === 'time_up' ? 'Keep watching' : 'Watch'}
              </Button>
            )}
          </>
        )}
      </div>
      {shown.error && <Notice error={shown.error} />}
      {shown.phase === 'ended' && shown.ending && (
        <p role="status" className="text-sm text-muted-foreground">
          {endings[shown.ending]}
        </p>
      )}
      <div ref={frame} className="grid min-w-0 gap-2">
        {shown.phase === 'connecting' && !shown.screen && (
          <p role="status" className="rounded-lg border bg-muted/50 px-4 py-16 text-center text-sm">
            {shown.waking ? `The computer: ${states[shown.waking].toLowerCase()}…` : 'Connecting…'}
          </p>
        )}
        {active && shown.screen && (
          <>
            <BrowserBar view={view} screen={shown.screen} controlling={controlling} />
            <BrowserScreen
              view={view}
              screen={shown.screen}
              controlling={controlling}
              keyboard={keyboard}
            />
          </>
        )}
      </div>
    </section>
  )
}
