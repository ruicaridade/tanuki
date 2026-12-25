import { Badge } from '@/components/ui/badge'
import { Card } from '@/components/ui/card'
import { href } from '@/navigation'
import { Notice } from '@/ui/Notice'
import { disk, levels, states, useFleet } from './api'
import { PageSkeleton } from './PageSkeleton'
import { Warning } from './Warning'

const needs = { any: 'a computer', sandbox: 'a sandbox', vm: 'a virtual machine' }

export const Fleet = () => {
  const query = useFleet()
  const fleet = query.data
  if (!fleet) {
    return query.error ? (
      <Notice error={query.error} retry={() => void query.refetch()} />
    ) : (
      <PageSkeleton />
    )
  }
  return (
    <div className="mx-auto grid max-w-4xl grid-cols-1 gap-6">
      <h1>Computers</h1>
      <p className="text-muted-foreground">
        {fleet.awake} of {fleet.awake_limit} awake
        {fleet.waiting > 0 && `, ${fleet.waiting} waiting for room`}
        {fleet.levels[0] && ` · New computers run in: ${levels[fleet.levels[0]]}`}
      </p>
      {fleet.problem && <Warning>The cluster can&apos;t be read: {fleet.problem}</Warning>}
      {fleet.weak && (
        <Warning>
          This cluster has no gVisor, Kata or Nitro runtime, so computers are hardened containers that
          share the host&apos;s kernel. Install one of them to separate bots from the host.
        </Warning>
      )}
      {fleet.refused.length > 0 && (
        <section className="grid gap-3">
          <h2 className="font-semibold">Can&apos;t use a computer here</h2>
          <p className="text-sm text-muted-foreground">
            These bots require stronger isolation than this cluster offers. Add a runtime, or lower the
            requirement in the bot&apos;s profile.
          </p>
          <Card className="gap-0 divide-y py-0 shadow-xs">
            {fleet.refused.map((bot) => (
              <a
                key={bot.bot}
                href={href('bots', bot.bot, 'profile')}
                className="flex items-center justify-between gap-3 p-4 text-sm hover:bg-muted/50"
              >
                <span className="font-medium">{bot.display_name}</span>
                <span className="text-muted-foreground">Needs {needs[bot.needs]}</span>
              </a>
            ))}
          </Card>
        </section>
      )}
      {query.error && <Notice error={query.error} retry={() => void query.refetch()} />}
      {fleet.computers.length ? (
        <Card className="gap-0 divide-y py-0 shadow-xs">
          {fleet.computers.map((computer) => (
            <a
              key={computer.bot}
              href={href('bots', computer.bot, 'computers')}
              className="flex items-center gap-3 p-4 hover:bg-muted/50 sm:px-5"
            >
              <span className="grid min-w-0 flex-1 gap-1">
                <span className="text-sm font-medium">{computer.display_name}</span>
                <span className="text-xs text-muted-foreground wrap-anywhere">
                  {computer.problem ??
                    [
                      computer.level && levels[computer.level],
                      disk(computer),
                      computer.background > 0 && computer.background + ' in the background',
                    ]
                      .filter(Boolean)
                      .join(' · ')}
                </span>
              </span>
              <Badge variant={computer.state === 'awake' ? 'default' : 'secondary'}>
                {states[computer.state]}
              </Badge>
            </a>
          ))}
        </Card>
      ) : (
        <Notice>No bot has used its computer yet. One starts with a bot&apos;s first command.</Notice>
      )}
    </div>
  )
}
