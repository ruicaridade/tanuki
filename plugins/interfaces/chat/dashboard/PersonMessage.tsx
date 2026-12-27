import type { ReactNode } from 'react'
import { MessageRow } from './MessageRow'

type Props = {
  person: string | null
  own: boolean
  at?: string
  children: ReactNode
}

export const PersonMessage = ({ person, own, at, children }: Props) => {
  const handle = person?.split('@')[0] ?? 'someone who left'
  const name = handle.charAt(0).toUpperCase() + handle.slice(1)
  return (
    <MessageRow
      name={own ? 'You' : name}
      title={person ?? undefined}
      at={at}
      portrait={
        <span
          aria-hidden
          className="grid size-7 place-items-center rounded-full bg-secondary text-xs font-semibold"
        >
          {name.charAt(0)}
        </span>
      }
    >
      <p className="text-base leading-relaxed whitespace-pre-wrap wrap-anywhere">{children}</p>
    </MessageRow>
  )
}
