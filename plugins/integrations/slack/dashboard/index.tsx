import { lazy } from 'react'
import { request } from '@/api'
import type { DashboardExtension } from '@/extensions/types'
import { slackTeams, type SlackTeam } from './api'
const SlackPanel = lazy(() => import('./Slack').then((m) => ({ default: m.SlackPanel })))
const subtitle = ({ removing, unreachable_apps: unreachable }: SlackTeam) => {
  if (removing) {
    return 'Slack workspace · Being removed'
  }
  if (unreachable) {
    return `Slack workspace · ${unreachable} ${unreachable === 1 ? 'bot' : 'bots'} not connected`
  }
  return 'Slack workspace'
}

export default {
  connection: {
    description: 'Create a Slack app for each bot and install it in your workspace.',
    list: async () =>
      (await request<SlackTeam[]>(slackTeams)).map((team) => ({
        name: team.team_id,
        subtitle: subtitle(team),
      })),
    create: lazy(() => import('./Slack').then((m) => ({ default: m.SlackGrant }))),
    detail: ({ name, workspace }) => <SlackPanel team={name} workspace={workspace} />,
    setup: lazy(() => import('./Slack').then((m) => ({ default: m.SlackSetup }))),
  },
  workflow: {
    matches: (flow, name) =>
      (flow.subscription.event_type.startsWith('slack.') &&
        flow.subscription.filter.conditions.some(
          (c) => c.field === 'team_id' && c.operator === 'equals' && c.value === name,
        )) ||
      !!flow.layout?.graph?.steps.some(
        (step) =>
          step.kind === 'output' &&
          step.delivery === 'plugin' &&
          step.plugin === 'slack' &&
          step.target?.replace(/^https:\/\/app\.slack\.com\/client\//, '').split('/')[0] === name,
      ),
  },
} satisfies DashboardExtension
