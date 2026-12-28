import { lazyPage } from './extensions/lazyPage'
import { mediaQuery } from './hooks/mediaQuery'

export const besidePage = mediaQuery('(min-width: 48rem)')
export const sidebar = lazyPage(() => import('./Sidebar').then((module) => module.Sidebar))
