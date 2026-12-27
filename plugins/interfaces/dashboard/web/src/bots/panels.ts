import { lazyPage } from '@/extensions/lazyPage'

export const list = lazyPage(() => import('./BotList').then((module) => module.BotList))
export const panel = lazyPage(() => import('./BotPanel').then((module) => module.BotPanel))
