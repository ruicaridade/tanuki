import { lazy, Suspense, useState } from 'react'
import { useQuery } from '@tanstack/react-query'
import { PawPrint, Pencil } from 'lucide-react'
import { Button } from '@/components/ui/button'
import type { Avatar, Bot } from '../api'
import { avatarLayers, firstAvatar } from './avatars'
import { AvatarPreview } from './AvatarPreview'

const AvatarStudio = lazy(() =>
  import('./AvatarStudio').then((module) => ({ default: module.AvatarStudio })),
)

type Props = { bot?: Bot; avatar?: Avatar; onChange?: (avatar: Avatar) => void }

export const AvatarEditor = ({ bot, avatar, onChange }: Props) => {
  const [open, setOpen] = useState(false)
  const layers = useQuery({ ...avatarLayers, enabled: open || !!avatar })
  const image =
    avatar && layers.data ? (
      <AvatarPreview avatar={avatar} layers={layers.data} />
    ) : bot ? (
      <img
        className="rounded-[inherit] size-full"
        src={'data:image/svg+xml;base64,' + bot.portrait}
        alt=""
      />
    ) : (
      <PawPrint className="size-7 text-primary" />
    )
  return (
    <div className="relative grid size-18 shrink-0 place-items-center rounded-[28%] bg-muted ring-4 ring-background">
      {onChange ? (
        <Button
          type="button"
          variant="ghost"
          size="icon"
          className="size-full rounded-[inherit] pointer-coarse:size-full hover:ring-2 hover:ring-ring/60"
          aria-label="Edit avatar"
          title="Edit avatar"
          onClick={() => setOpen(true)}
        >
          {image}
          <span className="absolute -right-1.5 -bottom-1.5 grid size-6 place-items-center rounded-full border bg-card text-foreground shadow-panel">
            <Pencil className="size-3" />
          </span>
        </Button>
      ) : (
        image
      )}
      {open && onChange && (
        <Suspense
          fallback={
            <span className="sr-only" role="status">
              Opening avatar editor…
            </span>
          }
        >
          <AvatarStudio
            initial={avatar ?? bot?.avatar ?? firstAvatar}
            layers={layers.data}
            error={layers.error}
            retry={() => void layers.refetch()}
            onClose={() => setOpen(false)}
            onApply={(next) => {
              onChange(next)
              setOpen(false)
            }}
          />
        </Suspense>
      )}
    </div>
  )
}
