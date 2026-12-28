import { useQuery } from '@tanstack/react-query'
import { Bot, Database, KeyRound, MonitorCog, Server, type LucideIcon } from 'lucide-react'
import { timeAgo } from '../api'
import { ConnectionIcon } from '../connections/ConnectionIcon'
import { SettingsSkeleton } from '../settings/SettingsSkeleton'
import { Notice } from '../ui/Notice'
import { RowMeta } from '../ui/Rows'
import { SettingsCard, SettingsRow, SettingsSection } from '../ui/Settings'
import { settingsLayout } from '../ui/settingsLayout'
import { detailOf, systemQuery, titleOf, type Part } from './system'

const icons: Record<Exclude<Part['kind'], 'plugin'>, LucideIcon> = {
  database: Database,
  plugin_host: Server,
  worker: Bot,
  computers: MonitorCog,
  sign_in: KeyRound,
}
const sections = [
  { status: 'not_working', title: 'Not working', dot: 'bg-destructive' },
  { status: 'working', title: 'Working', dot: 'bg-success' },
  { status: 'not_set_up', title: 'Not set up', dot: 'bg-muted-foreground/50' },
] as const

const PartIcon = ({ part }: { part: Part }) => {
  if (part.kind === 'plugin') {
    return <ConnectionIcon plugin={part.name ?? ''} small />
  }
  const Icon = icons[part.kind]
  return (
    <span
      aria-hidden
      className="grid size-6 shrink-0 place-items-center rounded-md border bg-muted text-foreground"
    >
      <Icon className="size-3.5" />
    </span>
  )
}

export const System = () => {
  const system = useQuery(systemQuery)
  if (!system.data) {
    return system.error ? (
      <Notice error={system.error} retry={() => void system.refetch()} />
    ) : (
      <SettingsSkeleton />
    )
  }
  return (
    <div className={settingsLayout}>
      {system.error && <Notice error={system.error} retry={() => void system.refetch()} />}
      {sections.map(({ status, title, dot }) => {
        const parts = system.data.filter((part) => part.status === status)
        return (
          parts.length > 0 && (
            <SettingsSection
              key={status}
              title={
                <>
                  <span aria-hidden className={'size-2 rounded-full ' + dot} />
                  {title}
                </>
              }
            >
              <SettingsCard>
                {parts.map((part) => (
                  <SettingsRow
                    key={part.kind + (part.name ?? '')}
                    icon={<PartIcon part={part} />}
                    title={titleOf(part)}
                    description={detailOf(part)}
                  >
                    {part.since && <RowMeta>{timeAgo(part.since)}</RowMeta>}
                  </SettingsRow>
                ))}
              </SettingsCard>
            </SettingsSection>
          )
        )
      })}
    </div>
  )
}
