import type { ReactNode } from 'react'
import { Dialog as DialogRoot, DialogContent, DialogHeader, DialogTitle } from '@/components/ui/dialog'

type Props = { title: string; children: ReactNode; onClose: () => void }
export const Dialog = ({ title, children, onClose }: Props) => (
  <DialogRoot
    open
    onOpenChange={(open) => {
      if (!open) {
        onClose()
      }
    }}
  >
    <DialogContent
      className="max-h-[92dvh] overflow-y-auto bg-popover text-popover-foreground sm:max-w-md p-5"
      aria-describedby={undefined}
      onOpenAutoFocus={(event) => {
        const target = event.target
        const input =
          target instanceof HTMLElement
            ? target.querySelector<HTMLElement>('[data-initial-focus]')
            : null
        if (input) {
          event.preventDefault()
          input.focus()
        }
      }}
    >
      <DialogHeader className="text-left">
        <DialogTitle>{title}</DialogTitle>
      </DialogHeader>
      <div className="min-w-0">{children}</div>
    </DialogContent>
  </DialogRoot>
)
