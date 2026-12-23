import { Cable } from 'lucide-react'
import { identities } from '@/extensions/identities'
export const ConnectionIcon = ({ plugin }: { plugin: string }) => {
  const Icon = identities[plugin]?.icon ?? Cable
  return (
    <span
      aria-hidden
      className="grid size-10 shrink-0 place-items-center rounded-xl bg-primary/10 text-primary"
    >
      <Icon className="size-5" />
    </span>
  )
}
