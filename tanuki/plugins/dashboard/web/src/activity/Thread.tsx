import { ArrowLeft, ArrowUpRight } from 'lucide-react'
import { base, dateTime, label, usePages, type Bot, type Turn } from '../api'
import { href } from '../navigation'
import { Button } from '../ui/Button'
import { Notice } from '../ui/Notice'
import { Portrait } from '../ui/Portrait'
import { Exchange } from './Exchange'
type Props = { bot: Bot; current: Turn; single: boolean; back: () => void }
export const Thread = ({ bot, current, single, back }: Props) => {
  const history = usePages<Turn>(
    'turns',
    base + '/turns?' + new URLSearchParams({ bot_id: bot.id, conversation: current.conversation }),
    40,
    true,
    !single,
  )
  const rows = single ? [current] : (history.data?.pages.flat().reverse() ?? [current])
  return (
    <section className="thread-body">
      <div className="flex items-center gap-3 border-b p-4">
        <Button
          aria-label="Back to list"
          className="lg:hidden"
          variant="ghost"
          size="smallIcon"
          onClick={back}
        >
          <ArrowLeft />
        </Button>
        <Portrait bot={bot} size={38} />
        <div className="min-w-0">
          <h2 className="truncate">{bot.display_name}</h2>
          <p className="text-muted-foreground text-xs">
            {label(current.source)} · {dateTime(current.occurred_at)}
          </p>
        </div>
        <Button className="ml-auto" variant="ghost" asChild size="smallIcon">
          <a aria-label="Open bot" href={href('bots', bot.name)}>
            <ArrowUpRight />
          </a>
        </Button>
      </div>
      <div className="p-5 overflow-auto grid gap-6">
        {history.error && <Notice error={history.error} />}
        {!single && history.hasNextPage && (
          <Button
            variant="secondary"
            onClick={() => void history.fetchNextPage()}
            disabled={history.isFetching}
          >
            Earlier turns
          </Button>
        )}
        {rows.map((turn) => (
          <Exchange key={turn.id} turn={turn} expanded={single} />
        ))}
      </div>
    </section>
  )
}
