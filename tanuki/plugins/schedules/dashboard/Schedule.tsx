import { Label } from '@/components/ui/label'
import { SelectItem } from '@/components/ui/select'
import { SelectField } from '@/ui/SelectField'
import { Input } from '@/components/ui/input'
import { useState } from 'react'
import { TimeZonePicker } from './TimeZonePicker'
import { days, timing } from '@plugins/workflows/dashboard/workflow'
type Props = { cron: string; zone: string; update: (changes: { cron?: string; zone?: string }) => void }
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
          <SelectField
            value={custom ? 'Custom' : frequency}
            onValueChange={(next) => {
              setCustom(next === 'Custom')
              if (next !== 'Custom') {
                change(time, next === 'Daily' ? '*' : next === 'Weekdays' ? '1-5' : '1')
              }
            }}
          >
            {['Daily', 'Weekdays', 'Weekly', 'Custom'].map((value) => (
              <SelectItem value={value} key={value}>
                {value}
              </SelectItem>
            ))}
          </SelectField>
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
            <SelectField value={day} onValueChange={(value) => change(time, value)}>
              {days.map((name, index) => (
                <SelectItem value={String(index)} key={name}>
                  {name}
                </SelectItem>
              ))}
            </SelectField>
          </Label>
        )
      )}
      <Label>
        Time zone
        <TimeZonePicker zone={zone} onChange={(zone) => update({ zone })} />
      </Label>
    </>
  )
}
