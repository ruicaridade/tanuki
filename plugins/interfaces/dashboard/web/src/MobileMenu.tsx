import type { ReactNode } from 'react'
import { Dialog as Drawer } from 'radix-ui'
import { sidebarLayout } from './layout'

type Props = { onClose: () => void; children: ReactNode }

export const MobileMenu = ({ onClose, children }: Props) => (
  <Drawer.Root open onOpenChange={onClose}>
    <Drawer.Portal>
      <Drawer.Overlay className="fixed inset-0 z-40 bg-black/40" />
      <Drawer.Content
        aria-describedby={undefined}
        className={
          sidebarLayout +
          ' fixed inset-y-0 left-0 z-40 w-72 max-w-[85vw] border-r pt-[env(safe-area-inset-top)] pb-[env(safe-area-inset-bottom)] outline-none motion-safe:animate-in motion-safe:slide-in-from-left motion-safe:duration-150'
        }
      >
        <Drawer.Title className="sr-only">Menu</Drawer.Title>
        {children}
      </Drawer.Content>
    </Drawer.Portal>
  </Drawer.Root>
)
