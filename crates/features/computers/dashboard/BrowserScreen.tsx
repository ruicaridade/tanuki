import { useEffect, useRef, type MouseEvent, type PointerEvent, type RefObject } from 'react'
import { Button } from '@/components/ui/button'
import { cn } from '@/lib/utils'
import { pressed, seed, typed, worn } from './keys'
import type { BrowserView, Screen } from './view'

const movePause = 50

const useFrames = (view: BrowserView, canvas: RefObject<HTMLCanvasElement | null>) =>
  useEffect(() => {
    let next: Blob | undefined
    let drawing = false
    const draw = async () => {
      drawing = true
      while (next) {
        const frame = next
        next = undefined
        const image = await createImageBitmap(frame).catch(() => undefined)
        const target = canvas.current
        if (image && target) {
          target.width = image.width
          target.height = image.height
          target.getContext('2d')?.drawImage(image, 0, 0)
        }
        image?.close()
      }
      drawing = false
    }
    view.onFrame = (frame) => {
      next = new Blob([frame], { type: 'image/jpeg' })
      if (!drawing) {
        void draw()
      }
    }
    return () => {
      view.onFrame = undefined
    }
  }, [view, canvas])

export const BrowserScreen = ({
  view,
  screen,
  controlling,
  keyboard,
}: {
  view: BrowserView
  screen: Screen
  controlling: boolean
  keyboard: RefObject<HTMLTextAreaElement | null>
}) => {
  const canvas = useRef<HTMLCanvasElement>(null)
  const before = useRef(seed)
  const moved = useRef(0)
  const down = useRef(false)
  const finger = useRef<{ x: number; y: number }>(undefined)
  const { width } = screen
  useFrames(view, canvas)

  useEffect(() => {
    const target = canvas.current
    if (!target || !controlling) {
      return
    }
    const scroll = (event: WheelEvent) => {
      event.preventDefault()
      const box = target.getBoundingClientRect()
      const scale = width / box.width
      view.send({
        kind: 'pointer',
        action: 'scroll',
        x: Math.min(Math.max((event.clientX - box.left) / box.width, 0), 1),
        y: Math.min(Math.max((event.clientY - box.top) / box.height, 0), 1),
        across: event.deltaX * scale,
        down: event.deltaY * scale * (event.deltaMode === 1 ? 20 : 1),
      })
    }
    target.addEventListener('wheel', scroll, { passive: false })
    return () => target.removeEventListener('wheel', scroll)
  }, [view, controlling, width])

  const place = ({ clientX, clientY, currentTarget }: MouseEvent) => {
    const box = currentTarget.getBoundingClientRect()
    return {
      x: Math.min(Math.max((clientX - box.left) / box.width, 0), 1),
      y: Math.min(Math.max((clientY - box.top) / box.height, 0), 1),
    }
  }

  const press = (event: MouseEvent, action: 'down' | 'up') => {
    down.current = action === 'down'
    view.send({
      kind: 'pointer',
      action,
      ...place(event),
      clicks: Math.min(Math.max(event.detail, 1), 3),
      right: event.button === 2,
    })
  }

  const drag = (event: PointerEvent) => {
    const last = finger.current
    if (event.pointerType !== 'touch' || !last || Date.now() - moved.current < movePause) {
      return
    }
    const scale = width / event.currentTarget.getBoundingClientRect().width
    view.send({
      kind: 'pointer',
      action: 'scroll',
      ...place(event),
      across: (last.x - event.clientX) * scale,
      down: (last.y - event.clientY) * scale,
    })
    finger.current = { x: event.clientX, y: event.clientY }
    moved.current = Date.now()
  }

  return (
    <div className="relative overflow-hidden rounded-lg border bg-white">
      <canvas
        ref={canvas}
        role="img"
        aria-label="The bot's browser"
        className={cn('block w-full select-none', controlling && 'touch-none')}
        style={{ aspectRatio: `${screen.width} / ${screen.height}` }}
        {...(controlling && {
          onContextMenu: (event) => event.preventDefault(),
          onMouseDown: (event) => {
            event.preventDefault()
            if (!matchMedia('(pointer: coarse)').matches) {
              keyboard.current?.focus({ preventScroll: true })
            }
            press(event, 'down')
          },
          onMouseUp: (event) => press(event, 'up'),
          onMouseLeave: (event) => down.current && press(event, 'up'),
          onMouseMove: (event) => {
            if (Date.now() - moved.current >= movePause) {
              moved.current = Date.now()
              view.send({ kind: 'pointer', action: 'move', ...place(event) })
            }
          },
          onPointerDown: (event) => {
            if (event.pointerType === 'touch') {
              finger.current = { x: event.clientX, y: event.clientY }
              event.currentTarget.setPointerCapture(event.pointerId)
            }
          },
          onPointerMove: drag,
          onPointerUp: () => (finger.current = undefined),
          onPointerCancel: () => (finger.current = undefined),
        })}
      />
      {controlling && (
        <textarea
          ref={keyboard}
          defaultValue={seed}
          aria-label="Types into the bot's browser. Press Shift and Escape to leave."
          autoCapitalize="off"
          autoComplete="off"
          autoCorrect="off"
          spellCheck={false}
          className="pointer-events-none absolute top-0 left-0 size-px resize-none text-base opacity-0"
          onFocus={({ currentTarget: field }) =>
            field.setSelectionRange(field.value.length, field.value.length)
          }
          onKeyDown={(event) => {
            if (event.key === 'Escape' && event.shiftKey) {
              event.currentTarget.blur()
              return
            }
            const input = pressed(event)
            if (input) {
              event.preventDefault()
              view.send(input)
            }
          }}
          onInput={({ currentTarget: field, nativeEvent }) => {
            typed(before.current, field.value).forEach(view.send)
            if (worn(field.value) && !(nativeEvent as InputEvent).isComposing) {
              field.value = seed
            }
            before.current = field.value
          }}
        />
      )}
      {screen.dialog !== null && (
        <div className="absolute inset-0 grid place-items-center bg-black/50 p-4">
          <div className="grid max-w-sm gap-4 rounded-lg border bg-card p-4 text-sm shadow-lg">
            <p className="wrap-anywhere">{screen.dialog || 'The page asks a question.'}</p>
            {controlling && (
              <div className="flex justify-end gap-2">
                <Button variant="ghost" onClick={() => view.send({ kind: 'key', key: 'Escape' })}>
                  Cancel
                </Button>
                <Button onClick={() => view.send({ kind: 'key', key: 'Enter' })}>OK</Button>
              </div>
            )}
          </div>
        </div>
      )}
    </div>
  )
}
