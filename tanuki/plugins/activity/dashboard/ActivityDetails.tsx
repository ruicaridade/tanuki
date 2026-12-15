import type { ReactNode } from 'react'

export const ActivityDetails = ({ children }: { children: ReactNode }) => (
  <dl className="mt-3 grid gap-x-5 gap-y-2 rounded-lg bg-muted p-4 text-xs first:mt-0 @xl:grid-cols-[auto_minmax(0,1fr)] [&_dt]:text-muted-foreground [&_dd]:font-mono [&_dd]:wrap-anywhere">
    {children}
  </dl>
)
