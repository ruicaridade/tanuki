import { SelectItem } from '@/components/ui/select'
import { SelectField } from '@/ui/SelectField'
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
        return Array.from(
          new Set(['api', ...workspace.triggers.filter((t) => !t.scope).map((t) => t.plugin)]),
        )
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
          <div className="grid grid-cols-[minmax(0,1fr)_6.25rem_2rem] items-center gap-1 [&_[data-slot=select-trigger]]:px-2 [&_[data-slot=select-trigger]]:gap-1">
            <SelectField
              aria-label="Field"
              value={c.field}
              onValueChange={(value) => edit(index, initial(value))}
            >
              {fields.map((field) => (
                <SelectItem key={field} value={field}>
                  {sourceBot(field) ? 'Bot' : field === 'origin_plugin' ? 'Source' : label(field)}
                </SelectItem>
              ))}
            </SelectField>
            <SelectField
              aria-label="Comparison"
              value={c.operator}
              onValueChange={(value) => edit(index, { operator: value })}
            >
              <SelectItem value="equals">is</SelectItem>
              <SelectItem value="not_equals">is not</SelectItem>
              {!isBoolean(c.field) && !sourceBot(c.field) && (
                <SelectItem value="contains">contains</SelectItem>
              )}
            </SelectField>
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
            <SelectField
              required
              placeholder="Choose a bot"
              aria-label="Source bot"
              value={String(c.value)}
              onValueChange={(value) => edit(index, { value })}
            >
              {bots.map((bot) => (
                <SelectItem key={bot.id} value={bot.id}>
                  {bot.display_name}
                </SelectItem>
              ))}
            </SelectField>
          ) : isBoolean(c.field) ? (
            <SelectField
              aria-label="Value"
              value={String(c.value)}
              onValueChange={(value) => edit(index, { value: value === 'true' })}
            >
              <SelectItem value="true">Yes</SelectItem>
              <SelectItem value="false">No</SelectItem>
            </SelectField>
          ) : choices(c.field).length && c.operator !== 'contains' ? (
            <SelectField
              required
              placeholder="Choose a value"
              aria-label="Value"
              value={String(c.value)}
              onValueChange={(value) => edit(index, { value })}
            >
              {choices(c.field).map((item) => (
                <SelectItem key={item} value={item}>
                  {item === 'api' ? 'Chat and API' : item === 'origin' ? 'Reply at source' : label(item)}
                </SelectItem>
              ))}
            </SelectField>
          ) : (
            <div className="flex gap-2">
              {!trigger?.scope && (
                <SelectField
                  aria-label="Value type"
                  value={typeof c.value === 'string' ? 'text' : String(c.value)}
                  onValueChange={(v) => {
                    edit(index, { value: v === 'text' ? '' : v === 'null' ? null : v === 'true' })
                  }}
                >
                  <SelectItem value="text">Text</SelectItem>
                  <SelectItem value="true">Yes</SelectItem>
                  <SelectItem value="false">No</SelectItem>
                  <SelectItem value="null">Empty</SelectItem>
                </SelectField>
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
