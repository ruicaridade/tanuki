import { useSyncExternalStore } from 'react'
export const href = (...parts: string[]) => '#/' + parts.map(encodeURIComponent).join('/')
export const go = (...parts: string[]) => {
  location.hash = href(...parts)
}
const subscribe = (listener: () => void) => {
  window.addEventListener('hashchange', listener)
  return () => window.removeEventListener('hashchange', listener)
}
const parse = (hash: string) =>
  hash
    .slice(2)
    .split('/')
    .map((part) => {
      try {
        return decodeURIComponent(part)
      } catch {
        return ''
      }
    })
export const readRoute = () => parse(location.hash)
export const useRoute = () => parse(useSyncExternalStore(subscribe, () => location.hash))
