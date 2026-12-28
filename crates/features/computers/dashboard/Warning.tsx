import type { ReactNode } from 'react'
import { TriangleAlert } from 'lucide-react'

export const Warning = ({ children }: { children: ReactNode }) => (
  <div role="status" className="flex gap-2.5 rounded-lg border bg-muted/50 p-3 text-sm leading-relaxed">
    <TriangleAlert className="mt-0.5 size-4 shrink-0" aria-hidden />
    <span className="min-w-0 wrap-anywhere">{children}</span>
  </div>
)
