import { Label } from '@/components/ui/label'
import { SelectItem } from '@/components/ui/select'
import { SelectField } from '@/ui/SelectField'
import { Input } from '@/components/ui/input'
import { useState } from 'react'
import { TimeZonePicker } from './TimeZonePicker'
import { days, timing } from '@plugins/automation/workflows/dashboard/workflow'
type Props = {
  runAt?: string
  cron: string
  zone: string
  update: (changes: { runAt?: string; cron?: string; zone?: string }) => void
}
export const Schedule = ({ runAt, cron, zone, update }: Props) => {
  const { day, time, frequency } = timing(cron)
  const [custom, setCustom] = useState(frequency === 'Custom')
  const once = runAt !== undefined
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
            value={once ? 'Once' : custom ? 'Custom' : frequency}
            onValueChange={(next) => {
              if (next === 'Once') {
                update({ runAt: new Date(Date.now() + 3600000).toISOString() })
                return
              }
              if (once) {
                update({ runAt: undefined })
              }
              setCustom(next === 'Custom')
              if (next !== 'Custom') {
                change(time, next === 'Daily' ? '*' : next === 'Weekdays' ? '1-5' : '1')
              }
            }}
          >
            {['Once', 'Daily', 'Weekdays', 'Weekly', 'Custom'].map((value) => (
              <SelectItem value={value} key={value}>
                {value}
              </SelectItem>
            ))}
          </SelectField>
        </Label>
        {!once && !custom && (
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
      {once ? (
        <Label>
          Run at (UTC)
          <Input
            type="datetime-local"
            required
            step="1"
            value={runAt ? new Date(runAt).toISOString().slice(0, 19) : ''}
            onChange={(event) => update({ runAt: event.target.value ? event.target.value + 'Z' : '' })}
          />
        </Label>
      ) : custom ? (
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
      {!once && (
        <Label>
          Time zone
          <TimeZonePicker zone={zone} onChange={(zone) => update({ zone })} />
        </Label>
      )}
    </>
  )
}
