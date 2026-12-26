import type { ReactNode } from 'react'

export const ActivityDetails = ({ children }: { children: ReactNode }) => (
  <dl className="mt-4 grid gap-x-6 gap-y-2 text-xs first:mt-0 @xl:grid-cols-[auto_minmax(0,1fr)] [&_dd]:wrap-anywhere @max-xl:[&_dd]:mb-1.5 [&_dt]:text-muted-foreground">
    {children}
  </dl>
)
