import { Badge } from '@/components/ui/badge'
import { href } from '@/navigation'
import { Notice } from '@/ui/Notice'
import { SettingsCard, SettingsSection, settingsLayout, settingsRow } from '@/ui/Settings'
import { disk, states, useFleet } from './api'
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
    <div className={settingsLayout}>
      <p className="text-muted-foreground">
        {fleet.awake} of {fleet.awake_limit} awake
        {fleet.waiting > 0 && `, ${fleet.waiting} waiting for room`}
        {fleet.isolation[0] && ` · New computers run in: ${fleet.isolation[0]}`}
      </p>
      {fleet.problem && <Warning>Bots can&apos;t use computers: {fleet.problem}</Warning>}
      {fleet.weak && (
        <Warning>
          This installation has no sandbox or virtual machines, so computers are hardened containers that
          share the host&apos;s kernel. Add one of them to separate bots from the host.
        </Warning>
      )}
      {fleet.refused.length > 0 && (
        <SettingsSection
          title="Can’t use a computer here"
          description="These bots require stronger isolation than this installation offers. Add a runtime, or lower the requirement in the bot’s profile."
        >
          <SettingsCard className="overflow-hidden">
            {fleet.refused.map((bot) => (
              <a
                key={bot.bot}
                href={href('bots', bot.bot, 'profile')}
                className={
                  settingsRow + ' justify-between transition-colors duration-75 hover:bg-muted/70'
                }
              >
                <span className="font-medium">{bot.display_name}</span>
                <span className="text-muted-foreground">Needs {needs[bot.needs]}</span>
              </a>
            ))}
          </SettingsCard>
        </SettingsSection>
      )}
      {query.error && <Notice error={query.error} retry={() => void query.refetch()} />}
      {fleet.computers.length ? (
        <SettingsCard className="overflow-hidden">
          {fleet.computers.map((computer) => (
            <a
              key={computer.bot}
              href={href('bots', computer.bot, 'computers')}
              className={settingsRow + ' transition-colors duration-75 hover:bg-muted/70'}
            >
              <span className="grid min-w-0 flex-1 gap-0.5">
                <span className="text-sm font-medium">{computer.display_name}</span>
                <span className="text-xs text-muted-foreground wrap-anywhere">
                  {computer.problem ??
                    [
                      computer.isolation,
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
        </SettingsCard>
      ) : (
        <Notice>No bot has used its computer yet. One starts with a bot&apos;s first command.</Notice>
      )}
    </div>
  )
}
