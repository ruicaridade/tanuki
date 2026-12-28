import { Cable } from 'lucide-react'
import { identities } from '@/extensions/identities'
import { cn } from '@/lib/utils'

type Props = { plugin: string; small?: boolean }

export const ConnectionIcon = ({ plugin, small }: Props) => {
  const Icon = identities[plugin]?.icon ?? Cable
  return (
    <span
      aria-hidden
      className={cn(
        'grid shrink-0 place-items-center border bg-muted text-foreground',
        small ? 'size-6 rounded-md [&>svg]:size-3.5' : 'size-9 rounded-lg [&>svg]:size-4.5',
      )}
    >
      <Icon />
    </span>
  )
}
