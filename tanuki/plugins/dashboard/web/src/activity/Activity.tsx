import { useState } from 'react'
import { useIsFetching } from '@tanstack/react-query'
import { ChartNoAxesColumn, ListTree, PlayCircle, RefreshCw } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { SelectItem } from '@/components/ui/select'
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs'
import { SearchInput } from '@/ui/SearchInput'
import { SelectField } from '@/ui/SelectField'
import { client, label, type Workspace } from '../api'
import { go, useRoute } from '../navigation'
import { ActivityHeading } from './ActivityHeading'
import { EventLog } from './EventLog'
import { activityFilters, botFilter, periodFilter, turnSearch } from './layout'
import { Turns } from './Turns'
import { Usage } from './Usage'
import { periods } from './pricing'

const tabs = [
  { key: 'turns', icon: PlayCircle },
  { key: 'events', icon: ListTree },
  { key: 'usage', icon: ChartNoAxesColumn },
]
export type FeedProps = { workspace: Workspace; query: string; search: string }

export const Activity = ({ workspace }: { workspace: Workspace }) => {
  const [, item, filter = '', range] = useRoute()
  const [search, setSearch] = useState('')
  const page = item === 'events' || item === 'usage' ? item : 'turns'
  const days = periods.find(({ value }) => value === range)?.value ?? (page === 'usage' ? '7' : '')
  const parameters = new URLSearchParams()
  if (filter) {
    parameters.set('bot_id', filter)
  }
  if (days && page !== 'events') {
    parameters.set('days', days)
  }
  const query = parameters.size ? '?' + parameters.toString() : ''
  const refreshing = useIsFetching({ queryKey: [page] }) > 0
  const props = { workspace, query, search: search.trim().toLowerCase() }
  return (
    <>
      <ActivityHeading>
        <div className="flex items-center gap-4">
          <span className="hidden items-center gap-2 text-xs text-muted-foreground sm:flex">
            <span className="size-1.5 rounded-full bg-success" />
            Auto-refresh on
          </span>
          <Button
            variant="outline"
            size="sm"
            disabled={refreshing}
            onClick={() => void client.invalidateQueries({ queryKey: [page] })}
          >
            <RefreshCw className={refreshing ? 'animate-spin' : ''} />
            Refresh
          </Button>
        </div>
      </ActivityHeading>
      <Tabs
        value={page}
        onValueChange={(tab) => {
          setSearch('')
          go('activity', tab, filter, days)
        }}
      >
        <TabsList aria-label="Activity" variant="line" className="max-sm:justify-between max-sm:gap-1">
          {tabs.map(({ key, icon: Icon }) => (
            <TabsTrigger key={key} value={key}>
              <Icon aria-hidden />
              {label(key)}
            </TabsTrigger>
          ))}
        </TabsList>
        <div className={activityFilters + ' my-3'}>
          {page !== 'usage' && (
            <SearchInput
              className={page === 'turns' ? turnSearch : 'max-w-sm'}
              aria-label="Search loaded activity"
              placeholder={page === 'turns' ? 'Search turns…' : 'Search events…'}
              value={search}
              onChange={(e) => setSearch(e.target.value)}
            />
          )}
          <SelectField
            className={page === 'events' ? 'max-w-32 sm:max-w-52' : botFilter}
            aria-label="Filter by bot"
            value={filter || 'all'}
            onValueChange={(value) => go('activity', page, value === 'all' ? '' : value, days)}
          >
            <SelectItem value="all">All bots</SelectItem>
            {workspace.bots.map((bot) => (
              <SelectItem key={bot.id} value={bot.id}>
                {bot.display_name}
              </SelectItem>
            ))}
          </SelectField>
          {page !== 'events' && (
            <SelectField
              className={periodFilter}
              aria-label="Time period"
              value={days || 'all'}
              onValueChange={(value) => go('activity', page, filter, value === 'all' ? '' : value)}
            >
              {page === 'turns' && <SelectItem value="all">All dates</SelectItem>}
              {periods.map(({ value, label }) => (
                <SelectItem key={value} value={value}>
                  {label}
                </SelectItem>
              ))}
            </SelectField>
          )}
        </div>
        <TabsContent value="events">
          <EventLog {...props} />
        </TabsContent>
        <TabsContent value="turns">
          <Turns {...props} key={page + query} />
        </TabsContent>
        <TabsContent value="usage">
          <Usage workspace={workspace} query={query} days={days} />
        </TabsContent>
      </Tabs>
    </>
  )
}
