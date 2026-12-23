import { Slot } from '@/extensions/Slot'
import type { PageProps } from '@/extensions/types'
import { channelsFor } from '@/extensions/registry'
import { CardSkeleton } from '@/ui/Loading'

export const Channels = ({ workspace }: PageProps) => (
  <div className="mx-auto grid max-w-4xl grid-cols-1 gap-10">
    <header className="grid gap-2">
      <h1>Channels</h1>
      <p className="text-muted-foreground">
        Talk to your bots in the apps you already use. Link yourself, and the bots know it’s you.
      </p>
    </header>
    {channelsFor(workspace).map(({ name, title, description, icon: Icon, component: Content }) => (
      <section key={name} aria-labelledby={'channel-' + name} className="grid gap-4">
        <header className="grid gap-1">
          <h2 id={'channel-' + name} className="flex items-center gap-2">
            <Icon className="size-5 text-muted-foreground" aria-hidden />
            {title}
          </h2>
          <p className="text-sm text-muted-foreground">{description}</p>
        </header>
        <Slot name={title} fallback={<CardSkeleton label={title} count={1} />}>
          <Content />
        </Slot>
      </section>
    ))}
  </div>
)
