import type { ReactNode } from 'react'
import { dateTime } from '@/api'

type Props = {
  portrait: ReactNode
  name: string
  title?: string
  at?: string
  actions?: ReactNode
  children: ReactNode
}

export const MessageRow = ({ portrait, name, title, at, actions, children }: Props) => (
  <article className="group/row my-5 grid grid-cols-[1.75rem_minmax(0,1fr)] gap-x-3">
    {portrait}
    <div className="min-w-0">
      <div className="flex min-h-7 items-center gap-2">
        <strong className="min-w-0 truncate font-semibold" title={title}>
          {name}
        </strong>
        {at && (
          <time className="shrink-0 text-xs text-muted-foreground" dateTime={at}>
            {dateTime(at)}
          </time>
        )}
        {actions}
      </div>
      {children}
    </div>
  </article>
)
