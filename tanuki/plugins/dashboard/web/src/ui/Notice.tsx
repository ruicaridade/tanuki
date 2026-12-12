import { Button } from './Button'
import { LoaderCircle } from 'lucide-react'
import type { ReactNode } from 'react'
export const Notice = ({
  children,
  error,
  retry,
  loading,
}: {
  children?: ReactNode
  error?: Error | null
  retry?: () => void
  loading?: boolean
}) => {
  if (error) {
    return (
      <div
        role="alert"
        className="flex gap-3 items-center justify-between p-3 text-sm rounded-lg bg-danger/10 text-danger"
      >
        {error.message}
        {retry && (
          <Button size="sm" variant="outline" onClick={retry}>
            Retry
          </Button>
        )}
      </div>
    )
  }
  return (
    <div
      role="status"
      className="grid justify-items-center text-center text-muted-foreground gap-3 px-4 py-12"
    >
      {loading && <LoaderCircle className="animate-spin" aria-hidden />}
      {children ?? 'Loading…'}
    </div>
  )
}
