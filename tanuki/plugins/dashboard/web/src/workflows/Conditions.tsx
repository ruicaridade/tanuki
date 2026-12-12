import { X, Plus } from 'lucide-react'
import { label, type Condition } from '../api'
import { Button } from '../ui/Button'
type Props = { fields: string[]; conditions: Condition[]; set: (next: Condition[]) => void }
export const Conditions = ({ fields, conditions, set }: Props) => {
  const edit = (index: number, change: Partial<Condition>) =>
    set(conditions.map((c, i) => (i === index ? { ...c, ...change } : c)))
  return (
    <>
      {conditions.map((c, index) => (
        <fieldset className="grid gap-2" key={index}>
          <div className="flex gap-2">
            <select
              aria-label="Field"
              value={c.field}
              onChange={(e) => edit(index, { field: e.target.value })}
            >
              {fields.map((field) => (
                <option key={field} value={field}>
                  {label(field)}
                </option>
              ))}
            </select>
            <select
              aria-label="Comparison"
              value={c.operator}
              onChange={(e) => edit(index, { operator: e.target.value })}
            >
              <option value="equals">is</option>
              <option value="not_equals">is not</option>
              <option value="contains">contains</option>
            </select>
            <Button
              variant="ghost"
              size="smallIcon"
              type="button"
              aria-label="Remove filter"
              onClick={() => set(conditions.filter((_, i) => i !== index))}
            >
              <X />
            </Button>
          </div>
          <div className="flex gap-2">
            <select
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
            </select>
            {typeof c.value === 'string' && (
              <input
                aria-label="Value"
                required
                placeholder="Value"
                value={c.value}
                onChange={(e) => edit(index, { value: e.target.value })}
              />
            )}
          </div>
        </fieldset>
      ))}
      {fields.length > 0 && (
        <Button
          type="button"
          size="sm"
          variant="outline"
          onClick={() => set([...conditions, { field: fields[0] ?? '', operator: 'equals', value: '' }])}
        >
          <Plus />
          Add filter
        </Button>
      )}
    </>
  )
}
