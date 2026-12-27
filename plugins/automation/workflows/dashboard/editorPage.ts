import { lazyPage } from '@/extensions/lazyPage'

export const editor = lazyPage(() => import('./Editor').then((module) => module.Editor))
