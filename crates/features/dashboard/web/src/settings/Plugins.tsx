import { useMutation } from '@tanstack/react-query'
import { Switch } from '@/components/ui/switch'
import { label } from '../api'
import { ConnectionIcon } from '../connections/ConnectionIcon'
import { SettingsCard, SettingsRow, SettingsSection } from '../ui/Settings'
import { Locked } from './Locked'
import { saveSettings, type PluginItem } from './settings'

export const Plugins = ({ plugins }: { plugins: PluginItem[] }) => {
  const change = useMutation({
    mutationFn: ({ name, enabled }: Pick<PluginItem, 'name' | 'enabled'>) =>
      saveSettings('/plugins/' + encodeURIComponent(name), 'PUT', { enabled }),
  })
  const sorted = [...plugins].sort(
    (a, b) => Number(a.locked) - Number(b.locked) || label(a.name).localeCompare(label(b.name)),
  )
  return (
    <SettingsSection title="Plugins">
      <SettingsCard>
        {sorted.map(({ name, enabled, locked }) => (
          <SettingsRow
            key={name}
            icon={<ConnectionIcon plugin={name} small />}
            title={label(name)}
            description={
              change.error &&
              change.variables.name === name && (
                <span role="alert" className="text-destructive">
                  {change.error.message}
                </span>
              )
            }
          >
            {locked && <Locked />}
            <Switch
              aria-label={label(name)}
              checked={
                change.isPending && change.variables.name === name ? change.variables.enabled : enabled
              }
              disabled={locked || change.isPending}
              onCheckedChange={(enabled) => change.mutate({ name, enabled })}
            />
          </SettingsRow>
        ))}
      </SettingsCard>
    </SettingsSection>
  )
}
