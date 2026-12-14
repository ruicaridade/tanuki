import { feedLayout } from './layout'
import { FeedSkeleton } from './FeedSkeleton'
import { ActivityDetails } from './ActivityDetails'
import { Card } from '@/components/ui/card'
import { base, label, usePages, type Change } from '../api'
import { Notice } from '../ui/Notice'
import { Button } from '@/components/ui/button'
import { ActivityRow } from './ActivityRow'
import type { FeedProps } from './Activity'
export const EventLog = ({ workspace, query, search }: FeedProps) => {
  const events = usePages<Change>('events', base + '/events' + query, 40, true)
  const bots = new Map(workspace.bots.map((bot) => [bot.id, bot]))
  const rows =
    events.data?.pages
      .flat()
      .filter((row) =>
        [bots.get(row.bot_id)?.display_name, row.id, row.type, row.correlation_id, label(row.type)]
          .join(' ')
          .toLowerCase()
          .includes(search),
      ) ?? []
  if (events.error || events.isPending) {
    return events.error ? (
      <Notice error={events.error} retry={() => void events.refetch()} />
    ) : (
      <FeedSkeleton events />
    )
  }
  return (
    <Card className={feedLayout}>
      {rows.map((row) => {
        const bot = bots.get(row.bot_id)
        return (
          bot && (
            <ActivityRow key={row.id} bot={bot} event={row.type} at={row.occurred_at}>
              <ActivityDetails>
                <dt>Event type</dt>
                <dd>{row.type}</dd>
                <dt>Event ID</dt>
                <dd>{row.id}</dd>
                <dt>Correlation ID</dt>
                <dd>{row.correlation_id}</dd>
                <dt>Time</dt>
                <dd>{row.occurred_at}</dd>
              </ActivityDetails>
            </ActivityRow>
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
    </Card>
  )
}
