import { lazy, Suspense, useState } from 'react'
import { useIsFetching } from '@tanstack/react-query'
import { ChartNoAxesColumn, ListTree, PlayCircle, RefreshCw } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { SelectItem } from '@/components/ui/select'
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs'
import { PageActions, PageToolbar } from '@/ui/PageHeader'
import { SearchInput } from '@/ui/SearchInput'
import { SelectField } from '@/ui/SelectField'
import { client, label, type Workspace } from './api'
import { go, useRoute } from '@/navigation'
import { readFeed } from './feed'
import { FeedSkeleton } from './FeedSkeleton'
import { Turns } from './Turns'
import { UsageSkeleton } from './UsageSkeleton'
import { periods } from './pricing'

const EventLog = lazy(() => import('./EventLog').then((m) => ({ default: m.EventLog })))
const Usage = lazy(() => import('./Usage').then((m) => ({ default: m.Usage })))

const tabs = [
  { key: 'turns', icon: PlayCircle },
  { key: 'events', icon: ListTree },
  { key: 'usage', icon: ChartNoAxesColumn },
]
export type FeedProps = { workspace: Workspace; query: string; search: string }

export const Activity = ({ workspace }: { workspace: Workspace }) => {
  const { page, filter, days, query } = readFeed(useRoute())
  const [search, setSearch] = useState('')
  const refreshing = useIsFetching({ queryKey: [page] }) > 0
  const props = { workspace, query, search: search.trim().toLowerCase() }
  return (
    <Tabs
      className="min-h-full gap-0"
      value={page}
      onValueChange={(tab) => {
        setSearch('')
        go('activity', tab, filter, days)
      }}
    >
      <PageActions>
        <Button
          variant="ghost"
          size="icon-sm"
          aria-label="Refresh"
          title="Refresh now. This page also refreshes by itself."
          disabled={refreshing}
          onClick={() => void client.invalidateQueries({ queryKey: [page] })}
        >
          <RefreshCw className={refreshing ? 'animate-spin' : ''} />
        </Button>
      </PageActions>
      <PageToolbar>
        <TabsList aria-label="Activity" variant="line">
          {tabs.map(({ key, icon: Icon }) => (
            <TabsTrigger key={key} value={key}>
              <Icon aria-hidden />
              {label(key)}
            </TabsTrigger>
          ))}
        </TabsList>
        <div className="flex min-w-0 items-center gap-2 max-sm:w-full sm:ml-auto">
          {page !== 'usage' && (
            <SearchInput
              className="sm:w-52"
              aria-label="Search loaded activity"
              placeholder={page === 'turns' ? 'Search turns…' : 'Search events…'}
              value={search}
              onChange={(e) => setSearch(e.target.value)}
            />
          )}
          <SelectField
            className="w-auto max-w-40 rounded-full"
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
              className="w-auto rounded-full"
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
      </PageToolbar>
      <TabsContent value="events">
        <Suspense fallback={<FeedSkeleton events />}>
          <EventLog {...props} />
        </Suspense>
      </TabsContent>
      <TabsContent value="turns">
        <Turns {...props} key={page + query} />
      </TabsContent>
      <TabsContent value="usage">
        <Suspense fallback={<UsageSkeleton />}>
          <Usage workspace={workspace} query={query} days={days} />
        </Suspense>
      </TabsContent>
      {page !== 'usage' && (
        <p className="px-4 py-5 text-center text-xs text-muted-foreground">
          Private messages and replies stay hidden.
        </p>
      )}
    </Tabs>
  )
}
