import { Label } from '@/components/ui/label'
import { NativeSelect } from '@/components/ui/native-select'
import { Input } from '@/components/ui/input'
import { useState } from 'react'
import { days, timezone, timing } from '../workflows/workflow'
type Props = { cron: string; zone: string; update: (changes: { cron?: string; zone?: string }) => void }
const zones = Array.from(new Set([timezone, 'UTC', ...Intl.supportedValuesOf('timeZone')]))
export const Schedule = ({ cron, zone, update }: Props) => {
  const { day, time, frequency } = timing(cron)
  const [custom, setCustom] = useState(frequency === 'Custom')
  const change = (at: string, value: string) => {
    const [h, m] = at.split(':')
    if (h && m) {
      update({ cron: [Number(m), Number(h), '*', '*', value].join(' ') })
    }
  }
  return (
    <>
      <div className="flex flex-wrap gap-2">
        <Label className="min-w-28 flex-1">
          Repeat
          <NativeSelect
            value={custom ? 'Custom' : frequency}
            onChange={(e) => {
              const next = e.target.value
              setCustom(next === 'Custom')
              if (next !== 'Custom') {
                change(time, next === 'Daily' ? '*' : next === 'Weekdays' ? '1-5' : '1')
              }
            }}
          >
            {['Daily', 'Weekdays', 'Weekly', 'Custom'].map((value) => (
              <option key={value}>{value}</option>
            ))}
          </NativeSelect>
        </Label>
        {!custom && (
          <Label>
            At
            <Input
              className="w-34 px-2"
              type="time"
              required
              value={time}
              onChange={(e) => change(e.target.value, day)}
            />
          </Label>
        )}
      </div>
      {custom ? (
        <Label>
          Cron expression
          <Input
            required
            value={cron}
            maxLength={128}
            placeholder="0 8 * * *"
            onChange={(e) => update({ cron: e.target.value })}
          />
          <small>Minute, hour, day, month, weekday</small>
        </Label>
      ) : (
        frequency === 'Weekly' && (
          <Label>
            On
            <NativeSelect value={day} onChange={(e) => change(time, e.target.value)}>
              {days.map((name, index) => (
                <option value={index} key={name}>
                  {name}
                </option>
              ))}
            </NativeSelect>
          </Label>
        )
      )}
      <Label>
        Time zone
        <NativeSelect value={zone} onChange={(e) => update({ zone: e.target.value })}>
          {!zones.includes(zone) && <option>{zone}</option>}
          {zones.map((name) => (
            <option key={name}>{name}</option>
          ))}
        </NativeSelect>
      </Label>
    </>
  )
}
