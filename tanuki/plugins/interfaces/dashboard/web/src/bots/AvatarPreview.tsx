import type { Avatar } from '../api'
import type { Layer } from './avatars'

export const AvatarPreview = ({ avatar, layers }: { avatar: Avatar; layers: Layer[] }) => (
  <span className="relative block size-full overflow-hidden rounded-[inherit]" aria-hidden>
    {layers.map(({ name, options }) => {
      const part = avatar[name]
      return part && options[part] ? (
        <img
          key={name}
          className="absolute inset-0 size-full"
          src={'data:image/svg+xml;base64,' + options[part]}
          draggable={false}
          alt=""
        />
      ) : null
    })}
  </span>
)
