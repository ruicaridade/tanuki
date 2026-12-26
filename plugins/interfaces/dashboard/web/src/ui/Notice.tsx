import { Alert } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import type { ReactNode } from 'react'
export const Notice = ({
  children,
  error,
  retry,
}: {
  children?: ReactNode
  error?: Error | null
  retry?: () => void
}) => {
  if (error) {
    return (
      <Alert
        variant="destructive"
        className="flex gap-3 items-center justify-between rounded-lg border-destructive/25 bg-destructive/8 px-3 py-2 text-sm text-destructive"
      >
        {error.message}
        {retry && (
          <Button size="sm" variant="outline" onClick={retry}>
            Retry
          </Button>
        )}
      </Alert>
    )
  }
  return (
    <div
      role="status"
      className="grid justify-items-center text-center text-muted-foreground gap-3 px-4 py-14 text-sm"
    >
      {children}
    </div>
  )
}
