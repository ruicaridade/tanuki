import { useState } from 'react'
import { useMutation } from '@tanstack/react-query'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Notice } from '../ui/Notice'
import { SettingsCard, SettingsRow, SettingsSection } from '../ui/Settings'
import { Locked } from './Locked'
import { saveSettings, type LimitName, type Limits, type LimitsPatch } from './settings'

type Field = { name: LimitName; title: string; description?: string; dollars?: boolean; min: number }

const fields: Field[] = [
  {
    name: 'daily_usd',
    title: 'Daily spending of all bots',
    dollars: true,
    min: 0,
  },
  {
    name: 'default_daily_usd',
    title: 'Daily spending of each bot',
    description: 'Unless its owner sets a limit',
    dollars: true,
    min: 0,
  },
  {
    name: 'default_hourly_requests',
    title: 'Model requests of each bot in an hour',
    description: 'Unless its owner sets a limit',
    min: 1,
  },
  { name: 'bots_per_person', title: 'Bots each person can make', min: 0 },
]
const shown = (value: Limits[LimitName]) => (value === null ? '' : String(value))

export const LimitsForm = ({ limits }: { limits: Limits }) => {
  const [draft, setDraft] = useState<Partial<Record<LimitName, string>>>({})
  const changed = fields.filter(
    ({ name }) => draft[name] !== undefined && draft[name] !== shown(limits[name]),
  )
  const save = useMutation({
    mutationFn: () => {
      const patch: LimitsPatch = Object.fromEntries(
        changed.map(({ name, dollars }) => {
          const value = draft[name] ?? ''
          return [name, value === '' ? null : dollars ? value : Number(value)]
        }),
      )
      return saveSettings('/limits', 'PATCH', patch)
    },
    onSuccess: () => setDraft({}),
  })
  return (
    <form
      onSubmit={(event) => {
        event.preventDefault()
        save.mutate()
      }}
    >
      <SettingsSection
        title="Limits"
        action={
          changed.length > 0 && (
            <Button size="sm" disabled={save.isPending}>
              {save.isPending ? 'Saving…' : 'Save'}
            </Button>
          )
        }
      >
        <SettingsCard>
          {fields.map(({ name, title, description, dollars, min }) => {
            const locked = limits.locked.includes(name)
            return (
              <SettingsRow key={name} title={title} description={description}>
                {locked && <Locked />}
                {dollars && <span className="text-muted-foreground">$</span>}
                <Input
                  type="number"
                  className="w-28 text-right tabular-nums"
                  aria-label={title}
                  min={min}
                  step={dollars ? 'any' : 1}
                  required={name !== 'daily_usd'}
                  placeholder="No limit"
                  disabled={locked || save.isPending}
                  value={draft[name] ?? shown(limits[name])}
                  onChange={(event) => setDraft({ ...draft, [name]: event.target.value })}
                />
              </SettingsRow>
            )
          })}
        </SettingsCard>
        {save.error && <Notice error={save.error} />}
      </SettingsSection>
    </form>
  )
}
