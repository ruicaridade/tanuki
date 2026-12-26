import { useState } from 'react'
import { useMutation } from '@tanstack/react-query'
import { RotateCcw, Trash2 } from 'lucide-react'
import { dateTime, type Bot } from '@/api'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { CardSkeleton } from '@/ui/Loading'
import { Notice } from '@/ui/Notice'
import { BrowserPanel } from './BrowserPanel'
import { change, disk, levels, states, useComputer } from './api'
import { ResetDialog } from './ResetDialog'
import { Warning } from './Warning'

export const ComputerPanel = ({ bot }: { bot: Bot }) => {
  const [resetting, setResetting] = useState(false)
  const query = useComputer(bot)
  const restart = useMutation({ mutationFn: () => change(bot, '/restart', 'POST') })
  const computer = query.data

  if (!computer) {
    return query.error ? (
      <Notice error={query.error} retry={() => void query.refetch()} />
    ) : (
      <CardSkeleton label="computer" />
    )
  }

  const facts = [
    ['Runs in', computer.level && levels[computer.level]],
    ['Disk', disk(computer)],
    ['Commands in the background', computer.background || undefined],
    ['Sleeps after', Math.ceil(computer.idle_seconds / 60) + ' min without use'],
    ['Last change', computer.changed_at && dateTime(computer.changed_at)],
  ] as const

  return (
    <div className="grid gap-6">
      <section className="grid gap-4">
        <div className="flex flex-wrap items-center gap-3">
          <h3 className="font-semibold">Computer</h3>
          <Badge variant={computer.state === 'awake' ? 'default' : 'secondary'}>
            {states[computer.state]}
          </Badge>
        </div>
        <p className="text-sm leading-relaxed text-muted-foreground">
          {bot.display_name}{' '}
          {computer.browser
            ? 'runs commands, keeps files and uses a browser'
            : 'runs commands and keeps files'}{' '}
          here. All its conversations share one disk, which stays when the computer sleeps.
        </p>
        {computer.refusal && <Warning>{computer.refusal}.</Warning>}
        {computer.problem && <Warning>{computer.problem}</Warning>}
        {computer.disk_full && (
          <Warning>
            The disk is full. Ask {bot.display_name} to delete what it no longer needs, or reset the
            computer.
          </Warning>
        )}
        {computer.weak && !computer.refusal && (
          <Warning>
            This cluster has no sandbox or virtual machines, so the computer is a hardened container that
            shares the host&apos;s kernel.
          </Warning>
        )}
        <dl className="grid gap-x-6 gap-y-2 text-sm sm:grid-cols-[auto_1fr]">
          {facts.map(
            ([name, value]) =>
              value && (
                <div key={name} className="contents">
                  <dt className="text-muted-foreground">{name}</dt>
                  <dd className="mb-2 sm:mb-0">{value}</dd>
                </div>
              ),
          )}
        </dl>
        {computer.can_edit && (
          <div className="flex flex-wrap gap-2">
            <Button
              variant="outline"
              disabled={
                restart.isPending || computer.state === 'stopping' || computer.state === 'asleep'
              }
              onClick={() => restart.mutate()}
            >
              <RotateCcw />
              Restart
            </Button>
            <Button variant="outline" onClick={() => setResetting(true)}>
              <Trash2 />
              Reset…
            </Button>
          </div>
        )}
        {restart.error && <Notice error={restart.error} />}
      </section>
      {computer.can_edit && computer.browser && <BrowserPanel key={bot.name} bot={bot} />}
      {query.error && <Notice error={query.error} retry={() => void query.refetch()} />}
      {resetting && <ResetDialog bot={bot} close={() => setResetting(false)} />}
    </div>
  )
}
