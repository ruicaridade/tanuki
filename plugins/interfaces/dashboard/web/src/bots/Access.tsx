import { useState } from 'react'
import { accessLevels } from './accessLevels'
import { Badge } from '@/components/ui/badge'
import { Label } from '@/components/ui/label'
import { SelectItem } from '@/components/ui/select'
import { SelectField } from '@/ui/SelectField'
import { Input } from '@/components/ui/input'
import { Switch } from '@/components/ui/switch'
import { useQuery, useMutation } from '@tanstack/react-query'
import { X } from 'lucide-react'
import { botPath, request, client, keys, type Bot, Level, label } from '../api'
import { Button } from '@/components/ui/button'
import { Notice } from '../ui/Notice'
import { SettingsCard, SettingsRow, SettingsSection } from '../ui/Settings'

type Grant = { email: string; level: Level }
export const Access = ({ bot }: { bot: Bot }) => {
  const [level, setLevel] = useState<string>(Level.Use)
  const url = botPath(bot) + '/grants'
  const grants = useQuery({ queryKey: ['grants', bot.id], queryFn: () => request<Grant[]>(url) })
  const update = useMutation({
    mutationFn: (input: string | FormData) =>
      typeof input === 'string'
        ? request(url + '/' + encodeURIComponent(input), 'DELETE')
        : request(url, 'PUT', Object.fromEntries(input)),
    onSuccess: () => client.invalidateQueries(),
  })
  const openness = useMutation({
    mutationFn: (open: boolean) =>
      request(botPath(bot) + '/openness', 'PUT', { open_to_everyone: open }),
    onSuccess: () => client.invalidateQueries({ queryKey: keys.workspace }),
  })
  return (
    <SettingsSection
      title="Manage access"
      description="Editors change settings. Owners also manage access and can delete the bot."
    >
      <SettingsCard>
        <SettingsRow
          className="min-h-12 py-2"
          title="Everyone can use this bot"
          description="Anyone who can sign in, without being listed below."
        >
          <Switch
            aria-label="Everyone can use this bot"
            checked={bot.open_to_everyone}
            disabled={openness.isPending}
            onCheckedChange={(open) => openness.mutate(open)}
          />
        </SettingsRow>
      </SettingsCard>
      {openness.error && <Notice error={openness.error} />}
      <form
        className="flex flex-wrap items-end gap-3 rounded-xl border bg-card p-4"
        onSubmit={(e) => {
          e.preventDefault()
          const form = e.currentTarget
          update.mutate(new FormData(form), {
            onSuccess: () => {
              form.reset()
              setLevel(Level.Use)
            },
          })
        }}
      >
        <Label className="min-w-40 flex-1 max-@lg:basis-full">
          Email
          <Input type="email" placeholder="name@example.com" name="email" required />
        </Label>
        <Label>
          Access
          <SelectField className="min-w-28" name="level" value={level} onValueChange={setLevel}>
            {Object.entries(accessLevels).map(([value, title]) => (
              <SelectItem key={value} value={value}>
                {title}
              </SelectItem>
            ))}
          </SelectField>
        </Label>
        <Button disabled={update.isPending}>Set access</Button>
      </form>
      {(grants.error || update.error) && <Notice error={grants.error ?? update.error} />}
      {!!grants.data?.length && (
        <SettingsCard>
          {grants.data.map((row) => (
            <SettingsRow key={row.email} className="min-h-12 py-2" title={row.email}>
              <Badge variant="secondary">{label(row.level)}</Badge>
              <Button
                size="icon-sm"
                variant="ghost"
                aria-label={'Revoke access for ' + row.email}
                disabled={update.isPending}
                onClick={() => {
                  if (confirm('Revoke access for ' + row.email + '?')) {
                    update.mutate(row.email)
                  }
                }}
              >
                <X />
              </Button>
            </SettingsRow>
          ))}
        </SettingsCard>
      )}
    </SettingsSection>
  )
}
