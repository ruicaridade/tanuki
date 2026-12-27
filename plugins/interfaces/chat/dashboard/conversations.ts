import { lazyPage } from '@/extensions/lazyPage'

export const conversation = lazyPage(() =>
  import('./Conversation').then((module) => module.Conversation),
)
export const teamConversation = lazyPage(() =>
  import('./TeamConversation').then((module) => module.TeamConversation),
)
