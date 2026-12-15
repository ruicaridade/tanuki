import { Bot, CodeXml, Send } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Popover, PopoverAnchor, PopoverContent, PopoverTitle } from '@/components/ui/popover'
import { label } from './api'
import type { StepKind } from './graph'

const options = {
  agent: { icon: Bot, color: 'text-chart-2', description: 'Give a bot a task' },
  output: { icon: Send, color: 'text-chart-3', description: 'Send or save a result' },
  code: { icon: CodeXml, color: 'text-chart-4', description: 'Run code in the sandbox' },
}

type Props = {
  point: { x: number; y: number }
  kinds: StepKind[]
  before: boolean
  choose: (kind: StepKind) => void
  close: () => void
}

export const StepPicker = ({ point, kinds, before, choose, close }: Props) => {
  const title = before ? 'Add previous step' : 'Add next step'
  return (
    <Popover
      open
      onOpenChange={(open) => {
        if (!open) {
          close()
        }
      }}
    >
      <PopoverAnchor
        className="pointer-events-none fixed size-0"
        style={{ left: point.x, top: point.y }}
      />
      <PopoverContent
        aria-label={title}
        align={before ? 'end' : 'start'}
        sideOffset={8}
        collisionPadding={12}
        className="w-56 rounded-xl p-1.5"
      >
        <PopoverTitle className="px-2.5 py-1.5 text-xs text-muted-foreground">{title}</PopoverTitle>
        {kinds.map((kind) => {
          const { icon: Icon, color, description } = options[kind]
          return (
            <Button
              key={kind}
              type="button"
              variant="ghost"
              aria-label={label(kind)}
              onClick={() => choose(kind)}
              className="h-auto w-full justify-start gap-3 rounded-lg px-2.5 py-2 text-left"
            >
              <Icon className={color + ' size-5'} />
              <span className="grid gap-0.5">
                {label(kind)}
                <span className="text-xs font-normal text-muted-foreground">{description}</span>
              </span>
            </Button>
          )
        })}
      </PopoverContent>
    </Popover>
  )
}
