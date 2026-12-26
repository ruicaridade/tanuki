import { Slot } from '@/extensions/Slot'
import type { PageProps } from '@/extensions/types'
import { channelsFor } from '@/extensions/registry'
import { CardSkeleton } from '@/ui/Loading'
import { settingsLayout } from '@/ui/Settings'

export const Channels = ({ workspace }: PageProps) => (
  <div className={settingsLayout}>
    <p className="leading-relaxed text-muted-foreground">
      Talk to your bots in the apps you already use. Link yourself, and the bots know it’s you.
    </p>
    {channelsFor(workspace).map(({ name, title, description, icon: Icon, component: Content }) => (
      <section key={name} aria-labelledby={'channel-' + name} className="grid grid-cols-1 gap-3">
        <header className="grid gap-1">
          <h2 id={'channel-' + name} className="flex items-center gap-2 text-base">
            <Icon className="size-4 text-muted-foreground" aria-hidden />
            {title}
          </h2>
          <p className="text-muted-foreground">{description}</p>
        </header>
        <Slot name={title} fallback={<CardSkeleton label={title} count={1} />}>
          <Content />
        </Slot>
      </section>
    ))}
  </div>
)
