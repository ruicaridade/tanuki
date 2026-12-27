import { lazyPage } from '@/extensions/lazyPage'

export const teamPanel = lazyPage(() => import('./TeamPanel').then((module) => module.TeamPanel))
export const teamThread = lazyPage(() => import('./TeamThread').then((module) => module.TeamThread))
