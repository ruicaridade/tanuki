import { useQuery } from '@tanstack/react-query'
import { Shuffle, Bot as BotIcon } from 'lucide-react'
import { base, request, type Avatar, type Bot } from '../api'
import { Button } from '@/components/ui/button'
const choose = (items: string) => {
  const options = items.split(' ')
  return options[Math.floor(Math.random() * options.length)] ?? options[0] ?? ''
}
const randomAvatar = (): Avatar => ({
  shape: choose('round squircle pill bean drop ghost onigiri cloud star'),
  color: choose('tangerine lemon lime mint sky grape rose cocoa slate'),
  eyes: choose('open wide sparkle happy closed wink lidded dots'),
  mouth: choose('smile grin oh smirk flat cat blep fang'),
  hat: choose('party beanie tophat crown cap beret wizard chef sprout antenna'),
  ears: null,
  glasses: null,
  extra: null,
})

type Props = { bot?: Bot; avatar: Avatar | undefined; onShuffle?: (avatar: Avatar) => void }
export const AvatarEditor = ({ bot, avatar, onShuffle }: Props) => {
  const portrait = useQuery({
    queryKey: ['portrait', avatar],
    queryFn: () => request<string>(base + '/portrait', 'POST', avatar),
    enabled: !!avatar,
  })
  const image = portrait.data ?? bot?.portrait
  return (
    <div className="relative grid size-12 shrink-0 place-items-center rounded-xl bg-muted @lg:size-16">
      {!image && <BotIcon size={34} />}
      {image && (
        <img
          className="rounded-[inherit]"
          width="64"
          height="64"
          src={'data:image/svg+xml;base64,' + image}
          alt=""
        />
      )}
      {onShuffle && (
        <Button
          className="absolute -right-1.5 -bottom-1 size-7 bg-card shadow-sm dark:bg-card"
          variant="outline"
          size="icon-sm"
          type="button"
          aria-label="Shuffle avatar"
          title="Shuffle avatar"
          onClick={() => onShuffle(randomAvatar())}
        >
          <Shuffle />
        </Button>
      )}
      {portrait.error && (
        <span className="absolute top-full whitespace-nowrap text-xs text-destructive" role="alert">
          Preview unavailable
        </span>
      )}
    </div>
  )
}
