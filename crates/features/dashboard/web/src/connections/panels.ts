import { lazyPage } from '@/extensions/lazyPage'

export const connectionForm = lazyPage(() =>
  import('./ConnectionForm').then((module) => module.ConnectionForm),
)
export const connectionSettings = lazyPage(() =>
  import('./ConnectionSettings').then((module) => module.ConnectionSettings),
)
