import { useSyncExternalStore } from 'react'

export const mediaQuery = (query: string) => {
  const media = matchMedia(query)
  const subscribe = (changed: () => void) => {
    media.addEventListener('change', changed)
    return () => media.removeEventListener('change', changed)
  }
  const matches = () => media.matches
  return { matches, useMatches: () => useSyncExternalStore(subscribe, matches) }
}
