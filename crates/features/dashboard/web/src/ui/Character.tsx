import type { CSSProperties } from 'react'
import { cn } from '@/lib/utils'
import type { Avatar, Bot } from '../api'

const colors: Record<string, string> = {
  cocoa: '#c98f5c',
  grape: '#9a7af0',
  lemon: '#e3b92c',
  lime: '#8fc13c',
  mint: '#36bf9f',
  rose: '#ee7ba6',
  sky: '#4aa8ee',
  slate: '#7f93c8',
  tangerine: '#f58a4b',
}

export const characterStyle = (avatar?: Avatar) =>
  ({ '--character': colors[avatar?.color ?? ''] ?? 'var(--primary)' }) as CSSProperties

const blink =
  '@keyframes blink{0%,95%,100%{transform:scaleY(1)}97.5%{transform:scaleY(.08)}}' +
  '.eyes{animation:blink 5.5s infinite;transform-origin:64px 69px}' +
  '@media (prefers-reduced-motion:reduce){.eyes{animation:none}}'
const drawings = new Map<string, string>()

const draw = ({ id, portrait }: Bot) => {
  const saved = drawings.get(portrait)
  if (saved) {
    return saved
  }
  const drawing = new DOMParser().parseFromString(atob(portrait), 'image/svg+xml')
  const root = drawing.documentElement
  root.firstElementChild?.remove()
  const eyes = root.children[1]
  if (eyes) {
    const lids = drawing.createElementNS(root.namespaceURI, 'g')
    const style = drawing.createElementNS(root.namespaceURI, 'style')
    lids.setAttribute('class', 'eyes')
    lids.setAttribute('style', `animation-delay:-${(parseInt(id.slice(-4), 16) || 0) % 5500}ms`)
    style.textContent = blink
    eyes.replaceWith(lids)
    lids.append(eyes)
    root.prepend(style)
  }
  const image = 'data:image/svg+xml,' + encodeURIComponent(new XMLSerializer().serializeToString(root))
  drawings.set(portrait, image)
  return image
}

type Props = { bot: Bot; size: number; className?: string }

export const Character = ({ bot, size, className }: Props) => (
  <img
    alt=""
    draggable={false}
    width={size}
    height={size}
    src={draw(bot)}
    className={cn('shrink-0 select-none', className)}
  />
)
