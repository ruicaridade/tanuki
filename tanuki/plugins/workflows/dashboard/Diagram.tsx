import { CodeXml, Activity, Bell, Bot, Clock, Send, Reply, Zap } from 'lucide-react'
import type { Workspace } from './api'
import { arrange } from './graph'
import { schedule, type Draft } from './workflow'

type Props = { workspace: Workspace; draft: Draft }

export const Diagram = ({ workspace, draft }: Props) => {
  const steps = arrange(draft.steps).map((step) => ({ ...step, x: step.x / 4.2, y: step.y / 8 }))
  const positions = new Map(steps.map((step) => [step.id, step]))
  const width = Math.max(...steps.map((step) => step.x)) + 88
  const height = Math.max(...steps.map((step) => step.y)) * 2 + 80
  return (
    <svg
      viewBox={[-44, -height / 2, width, height].join(' ')}
      className="h-32 w-full bg-sidebar bg-[radial-gradient(var(--input)_0.8px,transparent_0.9px)] bg-size-[14px_14px] px-6 py-3"
      aria-hidden
    >
      {steps.map(
        (step) =>
          step.kind !== 'trigger' &&
          step.inputs.map((input) => {
            const from = positions.get(input)
            if (!from) {
              return null
            }
            const mid = (step.x + from.x) / 2
            return (
              <path
                key={step.id + ':' + input}
                d={`M${from.x} ${from.y} C${mid} ${from.y} ${mid} ${step.y} ${step.x} ${step.y}`}
                className="fill-none stroke-muted-foreground/60"
                strokeWidth={1.5}
                strokeDasharray={step.input_conditions?.[input] ? '4 3' : undefined}
              />
            )
          }),
      )}
      {steps.map((step) => {
        const bot = step.kind === 'agent' && workspace.bots.find((bot) => bot.id === step.bot_id)
        const Icon =
          step.kind === 'trigger'
            ? draft.trigger === schedule
              ? Clock
              : Zap
            : step.kind === 'agent'
              ? Bot
              : step.kind === 'code'
                ? CodeXml
                : step.delivery === 'plugin'
                  ? Send
                  : step.delivery === 'notification'
                    ? Bell
                    : step.delivery === 'activity'
                      ? Activity
                      : Reply
        return (
          <g key={step.id} transform={`translate(${step.x} ${step.y})`}>
            <rect x={-21} y={-20} width={42} height={42} rx={12} className="fill-foreground/5" />
            <rect x={-21} y={-21} width={42} height={42} rx={12} className="fill-card stroke-border" />
            {bot ? (
              <image
                href={'data:image/svg+xml;base64,' + bot.portrait}
                x={-16}
                y={-16}
                width={32}
                height={32}
                className="[clip-path:inset(0_round_8px)]"
              />
            ) : (
              <Icon
                x={-10}
                y={-10}
                size={20}
                className={step.kind === 'trigger' ? 'text-chart-1' : 'text-chart-3'}
              />
            )}
            {step.kind !== 'trigger' && (
              <circle cx={-21} r={2.5} className="fill-muted-foreground stroke-card" />
            )}
            {steps.some((next) => next.kind !== 'trigger' && next.inputs.includes(step.id)) && (
              <circle cx={21} r={2.5} className="fill-muted-foreground stroke-card" />
            )}
          </g>
        )
      })}
    </svg>
  )
}
