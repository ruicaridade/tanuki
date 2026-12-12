import { NativeSelect } from '@/components/ui/native-select'
import { Input } from '@/components/ui/input'
import { X, Plus } from 'lucide-react'
import type { Trigger } from './TriggerPicker'
import { label, type Bot, type Condition, type Workspace } from '../api'
import { Button } from '@/components/ui/button'
type Props = {
  trigger?: Trigger
  bots: Bot[]
  workspace: Workspace
  conditions: Condition[]
  set: (next: Condition[]) => void
}
export const Conditions = ({ trigger, bots, workspace, conditions, set }: Props) => {
  const fields = trigger?.fields ?? []
  const isBoolean = (field: string) => trigger?.boolean_fields.includes(field)
  const initial = (field: string) => ({ field, operator: 'equals', value: isBoolean(field) ? true : '' })
  const sourceBot = (field: string) => trigger?.scope && field === 'bot_id'

  const choices = (field: string) => {
    if (!trigger?.scope) {
      return []
    }
    switch (field) {
      case 'origin_plugin':
        return ['api', ...new Set(workspace.triggers.filter((t) => !t.scope).map((t) => t.plugin))]
      case 'plugin':
        return workspace.plugins
      case 'level':
      case 'previous_level':
        return ['use', 'edit', 'owner']
      case 'delivery':
        return ['none', 'origin']
      default:
        return []
    }
  }
  const edit = (index: number, change: Partial<Condition>) =>
    set(conditions.map((c, i) => (i === index ? { ...c, ...change } : c)))
  return (
    <>
      {conditions.length > 1 && <p>All filters must match.</p>}
      {conditions.map((c, index) => (
        <fieldset className="grid gap-2" key={index}>
          <div className="grid grid-cols-[minmax(0,1fr)_6.25rem_2rem] items-center gap-1 [&_select]:pl-2 [&_select]:pr-6">
            <NativeSelect
              aria-label="Field"
              value={c.field}
              onChange={(e) => edit(index, initial(e.target.value))}
            >
              {fields.map((field) => (
                <option key={field} value={field}>
                  {sourceBot(field) ? 'Bot' : field === 'origin_plugin' ? 'Source' : label(field)}
                </option>
              ))}
            </NativeSelect>
            <NativeSelect
              aria-label="Comparison"
              value={c.operator}
              onChange={(e) => edit(index, { operator: e.target.value })}
            >
              <option value="equals">is</option>
              <option value="not_equals">is not</option>
              {!isBoolean(c.field) && !sourceBot(c.field) && <option value="contains">contains</option>}
            </NativeSelect>
            <Button
              variant="ghost"
              size="icon-sm"
              type="button"
              aria-label="Remove filter"
              onClick={() => set(conditions.filter((_, i) => i !== index))}
            >
              <X />
            </Button>
          </div>
          {sourceBot(c.field) ? (
            <NativeSelect
              required
              aria-label="Source bot"
              value={String(c.value)}
              onChange={(e) => edit(index, { value: e.target.value })}
            >
              <option disabled value="">
                Choose a bot
              </option>
              {bots.map((bot) => (
                <option key={bot.id} value={bot.id}>
                  {bot.display_name}
                </option>
              ))}
            </NativeSelect>
          ) : isBoolean(c.field) ? (
            <NativeSelect
              aria-label="Value"
              value={String(c.value)}
              onChange={(e) => edit(index, { value: e.target.value === 'true' })}
            >
              <option value="true">Yes</option>
              <option value="false">No</option>
            </NativeSelect>
          ) : choices(c.field).length && c.operator !== 'contains' ? (
            <NativeSelect
              required
              aria-label="Value"
              value={String(c.value)}
              onChange={(e) => edit(index, { value: e.target.value })}
            >
              <option disabled value="">
                Choose a value
              </option>
              {choices(c.field).map((item) => (
                <option key={item} value={item}>
                  {item === 'api' ? 'Chat and API' : item === 'origin' ? 'Reply at source' : label(item)}
                </option>
              ))}
            </NativeSelect>
          ) : (
            <div className="flex gap-2">
              {!trigger?.scope && (
                <NativeSelect
                  aria-label="Value type"
                  value={typeof c.value === 'string' ? 'text' : String(c.value)}
                  onChange={(e) => {
                    const v = e.target.value
                    edit(index, { value: v === 'text' ? '' : v === 'null' ? null : v === 'true' })
                  }}
                >
                  <option value="text">Text</option>
                  <option value="true">Yes</option>
                  <option value="false">No</option>
                  <option value="null">Empty</option>
                </NativeSelect>
              )}
              {typeof c.value === 'string' && (
                <Input
                  aria-label="Value"
                  required
                  placeholder="Value"
                  value={c.value}
                  onChange={(e) => edit(index, { value: e.target.value })}
                />
              )}
            </div>
          )}
        </fieldset>
      ))}
      {fields.length > 0 && (
        <Button
          type="button"
          size="sm"
          variant="outline"
          onClick={() =>
            set([
              ...conditions,
              initial(fields.find((f) => !conditions.some((c) => c.field === f)) ?? fields[0] ?? ''),
            ])
          }
        >
          <Plus />
          Add filter
        </Button>
      )}
    </>
  )
}
