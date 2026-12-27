import type { ReactNode } from 'react'
import { dateTime } from '@/api'
import { cn } from '@/lib/utils'
import { toneOf } from './speakers'

export type Position = { first: boolean; last: boolean }

type Props = Position & {
  name: string
  title?: string
  own?: boolean
  portrait?: ReactNode
  at?: string
  actions?: ReactNode
  attached?: ReactNode
  children: ReactNode
}

const clock = (iso: string) =>
  new Date(iso).toLocaleTimeString(undefined, { hour: 'numeric', minute: '2-digit' })

export const Bubble = ({
  name,
  title,
  own = false,
  portrait,
  at,
  actions,
  attached,
  first,
  last,
  children,
}: Props) => (
  <article
    className={cn('group/bubble flex items-end gap-2', own && 'justify-end', first ? 'mt-5' : 'mt-1')}
  >
    {!own && <div className="w-7 shrink-0">{last && portrait}</div>}
    <div className={cn('grid max-w-[85%] min-w-0 gap-1', own && 'justify-items-end')}>
      <div className="flex min-w-0 items-center gap-1">
        <div
          className={cn(
            'min-w-0 rounded-[1.25rem] px-4 py-2',
            own ? 'bg-foreground text-background' : 'bg-secondary',
            last && (own ? 'rounded-br-sm' : 'rounded-bl-sm'),
          )}
        >
          {own ? (
            <span className="sr-only">You</span>
          ) : (
            <strong
              className={cn('block truncate text-sm font-semibold', toneOf(name), !first && 'sr-only')}
              title={title}
            >
              {name}
            </strong>
          )}
          <div className="flex flex-wrap items-end justify-end gap-x-3">
            <div className="mr-auto max-w-full min-w-0">{children}</div>
            {at && (
              <time
                className={cn(
                  'text-[0.6875rem] leading-5',
                  own ? 'text-background/70' : 'text-muted-foreground',
                )}
                dateTime={at}
                title={dateTime(at)}
              >
                {clock(at)}
              </time>
            )}
          </div>
        </div>
        {actions}
      </div>
      {attached}
    </div>
  </article>
)
