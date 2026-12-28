import { WorkflowOrigin } from './api'

export const groups = [
  {
    origin: WorkflowOrigin.User,
    title: 'User-created',
    description: 'Made by you and your team.',
  },
  {
    origin: WorkflowOrigin.Bot,
    title: 'Bot-created',
    description: 'Set up by your bots.',
  },
  {
    origin: WorkflowOrigin.System,
    title: 'System',
    description: 'Built into plugins. Read-only.',
  },
]
