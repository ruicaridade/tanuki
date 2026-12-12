import * as DialogPrimitive from '@radix-ui/react-dialog'
import { X } from 'lucide-react'
import type { ReactNode } from 'react'
import { Button } from './Button'

type Props = { title: string; children: ReactNode; onClose: () => void }
export const Dialog = ({ title, children, onClose }: Props) => (
  <DialogPrimitive.Root
    open
    onOpenChange={(open) => {
      if (!open) {
        onClose()
      }
    }}
  >
    <DialogPrimitive.Portal>
      <DialogPrimitive.Overlay className="fixed inset-0 z-40 bg-black/55 backdrop-blur-xs" />
      <DialogPrimitive.Content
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
        aria-describedby={undefined}
        className="fixed left-1/2 top-1/2 z-50 w-[calc(100%-24px)] max-h-[92dvh] -translate-x-1/2 -translate-y-1/2 overflow-auto rounded-2xl bg-card border shadow-2xl max-w-md"
      >
        <div className="flex justify-between gap-3 items-center sticky top-0 bg-card border-b px-5 py-3 z-10">
          <DialogPrimitive.Title className="text-lg font-semibold">{title}</DialogPrimitive.Title>
          <DialogPrimitive.Close asChild>
            <Button size="smallIcon" variant="ghost" aria-label="Close">
              <X />
            </Button>
          </DialogPrimitive.Close>
        </div>
        <div className="p-5">{children}</div>
      </DialogPrimitive.Content>
    </DialogPrimitive.Portal>
  </DialogPrimitive.Root>
)
