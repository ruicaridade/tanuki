import type { ComponentProps } from 'react'
import { Select, SelectContent, SelectTrigger, SelectValue } from '@/components/ui/select'
import { cn } from '@/lib/utils'

type Props = ComponentProps<typeof Select> & {
  'aria-label'?: string
  className?: string
  placeholder?: string
}

export const SelectField = ({
  children,
  className,
  placeholder,
  'aria-label': label,
  ...props
}: Props) => (
  <Select {...props}>
    <SelectTrigger
      aria-label={label}
      className={cn(
        'w-full min-w-0 font-normal disabled:bg-muted disabled:text-muted-foreground disabled:opacity-100 *:data-[slot=select-value]:block *:data-[slot=select-value]:truncate',
        className,
      )}
    >
      <SelectValue placeholder={placeholder} />
    </SelectTrigger>
    <SelectContent
      position="popper"
      align="start"
      collisionPadding={8}
      className="max-h-[min(20rem,var(--radix-select-content-available-height))] max-w-[calc(100vw-1rem)] rounded-lg"
    >
      {children}
    </SelectContent>
  </Select>
)
