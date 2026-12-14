import type { ReactNode } from 'react'

export const ActivityHeading = ({ children }: { children: ReactNode }) => (
  <>
    <div className="flex items-center gap-3 justify-between">
      <h1>Activity</h1>
      {children}{' '}
    </div>
    <p className="mt-2 mb-4 leading-relaxed text-muted-foreground">
      Check what triggered a bot and how it ran. Private messages and replies stay hidden.
    </p>
  </>
)
