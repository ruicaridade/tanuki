import { base, dateTime, label, usePages, type Change } from '../api'
import { Notice } from '../ui/Notice'
import { Button } from '../ui/Button'
import { Portrait } from '../ui/Portrait'
import type { FeedProps } from './Activity'
export const EventLog = ({ workspace, query, search }: FeedProps) => {
  const events = usePages<Change>('events', base + '/events' + query, 40, true)
  const rows =
    events.data?.pages
      .flat()
      .filter((row) =>
        [row.id, row.type, row.correlation_id, label(row.type)].join(' ').toLowerCase().includes(search),
      ) ?? []
  if (events.error || events.isPending) {
    return <Notice error={events.error} loading />
  }
  return (
    <div className="box divide-y">
      {rows.map((row) => {
        const bot = workspace.bots.find((item) => item.id === row.bot_id)
        return (
          bot && (
            <details key={row.id} className="p-4">
              <summary>
                <span className="inline-grid align-middle grid-cols-[auto_1fr] items-center gap-x-3 w-[90%] sm:grid-cols-[auto_1fr_2fr_auto]">
                  <Portrait bot={bot} size={32} />
                  <b className="truncate">{bot.display_name}</b>
                  <span className="col-start-2 sm:col-auto break-all font-mono text-xs text-primary">
                    {row.type}
                  </span>
                  <time
                    className="col-start-2 sm:col-auto text-muted-foreground text-xs"
                    dateTime={row.occurred_at}
                  >
                    {dateTime(row.occurred_at)}
                  </time>
                </span>
              </summary>
              <dl className="facts">
                <dt>Event ID</dt>
                <dd>{row.id}</dd>
                <dt>Correlation ID</dt>
                <dd>{row.correlation_id}</dd>
                <dt>Time</dt>
                <dd>{row.occurred_at}</dd>
              </dl>
            </details>
          )
        )
      })}
      {!rows.length && <Notice>No events found.</Notice>}
      {events.hasNextPage && (
        <Button
          className="m-3"
          variant="secondary"
          disabled={events.isFetching}
          onClick={() => void events.fetchNextPage()}
        >
          Older events
        </Button>
      )}
    </div>
  )
}
