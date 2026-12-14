import { Check } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { cn } from '@/lib/utils'
import { label, type Avatar } from '../api'
import { AvatarPreview } from './AvatarPreview'
import { optional, partName, type Layer } from './avatars'

type Props = {
  field: keyof Avatar
  avatar: Avatar
  layers: Layer[]
  grouped: boolean
  onChange: (avatar: Avatar) => void
}

export const AvatarOptions = ({ field, avatar, layers, grouped, onChange }: Props) => {
  const layer = layers.find(({ name }) => name === field)
  if (!layer) {
    return null
  }
  const choices = Object.keys(layer.options)
  const options = optional(field) ? [null, ...choices] : choices
  return (
    <fieldset className="mb-3 min-w-0 last:mb-0">
      <legend className={grouped ? 'mb-1 text-sm font-semibold' : 'sr-only'}>
        {field === 'extra' ? 'Details' : field === 'color' ? 'Backdrop' : label(field)}
      </legend>
      <div
        className={cn('grid gap-1.5', grouped ? 'grid-cols-4 sm:grid-cols-5' : 'grid-cols-4 sm:gap-2')}
      >
        {options.map((part) => {
          const selected = avatar[field] === part
          const next = { ...avatar, [field]: part }
          return (
            <Button
              key={part ?? 'none'}
              variant="ghost"
              aria-pressed={selected}
              className={cn(
                'relative h-auto min-w-0 flex-col gap-1 rounded-xl border border-transparent px-0 text-[11px] text-muted-foreground sm:text-xs',
                grouped ? 'py-1' : 'py-1.5',
                selected && 'border-primary bg-accent text-accent-foreground',
              )}
              onClick={() => onChange(next)}
            >
              <span
                className={cn('aspect-square w-4/5 rounded-[26%]', grouped ? 'max-w-11' : 'max-w-14')}
              >
                <AvatarPreview
                  avatar={field === 'eyes' ? { ...next, glasses: null } : next}
                  layers={layers}
                />
              </span>
              <span className="max-w-full truncate">{partName(part)}</span>
              {selected && (
                <span className="absolute top-0.5 right-0.5 grid size-4 place-items-center rounded-full bg-primary text-primary-foreground sm:size-5">
                  <Check className="size-3" strokeWidth={3} />
                </span>
              )}
            </Button>
          )
        })}
      </div>
    </fieldset>
  )
}
