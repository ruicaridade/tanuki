import { WorkflowOrigin } from '../api'

export const groups = [
  {
    origin: WorkflowOrigin.User,
    title: 'User-created',
    description: 'Workflows you and your team create in the dashboard or through the API.',
  },
  {
    origin: WorkflowOrigin.Bot,
    title: 'Bot-created',
    description:
      'Automations your bots set up through their tools, including schedules and event subscriptions.',
  },
  {
    origin: WorkflowOrigin.System,
    title: 'System',
    description:
      'Plugins add these read-only rules automatically. Each one tells a bot when to respond.',
  },
]
