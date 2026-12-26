import type { Bot } from '../api'
import { href } from '../navigation'
import { Character } from '../ui/Character'

const room = 12

export const Den = ({ bots, active }: { bots: Bot[]; active?: string }) => (
  <div className="dusk relative h-32 overflow-hidden rounded-lg">
    <div className="absolute inset-x-0 -bottom-1.5 flex items-end justify-center gap-1 px-4 sm:gap-3">
      {bots.slice(0, room).map((bot, index) => (
        <a
          key={bot.id}
          href={href('bots', bot.name)}
          aria-label={bot.display_name}
          data-active={active === bot.id}
          className="group/character relative shrink-0 rounded-xl transition-transform duration-300 ease-[cubic-bezier(0.34,1.7,0.5,1)] hover:-translate-y-2.5 focus-visible:-translate-y-2.5 data-[active=true]:-translate-y-2.5 max-sm:nth-[n+7]:hidden max-lg:nth-[n+9]:hidden"
        >
          <span className="pointer-events-none absolute -top-6 left-1/2 -translate-x-1/2 rounded-full bg-popover px-2 py-0.5 text-xs font-medium whitespace-nowrap opacity-0 shadow-elevated transition-opacity duration-100 group-hover/character:opacity-100 group-focus-visible/character:opacity-100 group-data-[active=true]/character:opacity-100">
            {bot.display_name}
          </span>
          <Character bot={bot} size={index % 3 === 1 ? 58 : 52} />
        </a>
      ))}
    </div>
  </div>
)
