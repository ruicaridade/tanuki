import type { Bot } from '../api'
export const Portrait = ({ bot, size = 44 }: { bot: Bot; size?: number }) => (
  <img
    className="rounded-[28%] shrink-0"
    width={size}
    height={size}
    src={'data:image/svg+xml;base64,' + bot.portrait}
    alt=""
  />
)
