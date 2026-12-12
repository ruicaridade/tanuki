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
      <div className="flex gap-2">
        <label className="flex-1">
          Repeat
          <select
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
          </select>
        </label>
        {!custom && (
          <label>
            At
            <input
              className="w-32"
              type="time"
              required
              value={time}
              onChange={(e) => change(e.target.value, day)}
            />
          </label>
        )}
      </div>
      {custom ? (
        <label>
          Cron expression
          <input
            required
            value={cron}
            maxLength={128}
            placeholder="0 8 * * *"
            onChange={(e) => update({ cron: e.target.value })}
          />
          <small>Minute, hour, day, month, weekday</small>
        </label>
      ) : (
        frequency === 'Weekly' && (
          <label>
            On
            <select value={day} onChange={(e) => change(time, e.target.value)}>
              {days.map((name, index) => (
                <option value={index} key={name}>
                  {name}
                </option>
              ))}
            </select>
          </label>
        )
      )}
      <label>
        Time zone
        <select value={zone} onChange={(e) => update({ zone: e.target.value })}>
          {!zones.includes(zone) && <option>{zone}</option>}
          {zones.map((name) => (
            <option key={name}>{name}</option>
          ))}
        </select>
      </label>
    </>
  )
}
