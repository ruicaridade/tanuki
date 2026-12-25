import type { KeyboardEvent } from 'react'
import type { Input } from './view'

export const seed = ' '.repeat(16)
const longest = 200
const special = new Set([
  'Enter',
  'Tab',
  'Escape',
  'Backspace',
  'Delete',
  'ArrowUp',
  'ArrowDown',
  'ArrowLeft',
  'ArrowRight',
  'Home',
  'End',
  'PageUp',
  'PageDown',
])

export const pressed = (event: KeyboardEvent): Input | undefined => {
  const { key, altKey: alt, shiftKey: shift } = event
  const control = event.ctrlKey || event.metaKey
  if (event.nativeEvent.isComposing) {
    return undefined
  }
  if (special.has(key)) {
    return { kind: 'key', key, control, alt, shift }
  }
  const shortcut = control && !event.getModifierState('AltGraph') && !(event.ctrlKey && alt)
  return shortcut && key.length === 1 && key.toLowerCase() !== 'v'
    ? { kind: 'key', key, control, alt, shift }
    : undefined
}

export const typed = (before: string, after: string): Input[] => {
  const shortest = Math.min(before.length, after.length)
  let start = 0
  while (start < shortest && before[start] === after[start]) {
    start += 1
  }
  let end = 0
  while (end < shortest - start && before.at(-1 - end) === after.at(-1 - end)) {
    end += 1
  }
  const removed = Array.from({ length: before.length - start - end }, (): Input => ({
    kind: 'key',
    key: 'Backspace',
  }))
  const lines = after.slice(start, after.length - end).split('\n')
  const added = lines.flatMap((line, index): Input[] => [
    ...(index ? [{ kind: 'key', key: 'Enter' } as const] : []),
    ...(line ? [{ kind: 'text', text: line } as const] : []),
  ])
  return [...removed, ...added]
}

export const worn = (value: string) => value.length < seed.length || value.length > longest
