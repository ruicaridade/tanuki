import { LockKeyhole } from 'lucide-react'

const reason = 'Set where Tanuki is deployed'

export const Locked = () => (
  <span role="img" aria-label={reason} title={reason} className="text-muted-foreground">
    <LockKeyhole aria-hidden className="size-3.5" />
  </span>
)
