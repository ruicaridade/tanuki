import { useSyncExternalStore } from 'react'

const wide = matchMedia('(min-width: 900px)')
const subscribe = (changed: () => void) => {
  wide.addEventListener('change', changed)
  return () => wide.removeEventListener('change', changed)
}
export const isWide = () => wide.matches
export const useWideLayout = () => useSyncExternalStore(subscribe, isWide)
