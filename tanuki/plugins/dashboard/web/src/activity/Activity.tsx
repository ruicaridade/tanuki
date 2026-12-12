import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs'
import { SelectItem } from '@/components/ui/select'
import { SelectField } from '@/ui/SelectField'
import { SearchInput } from '@/ui/SearchInput'
import { useState } from 'react'
import { useIsFetching } from '@tanstack/react-query'
import { RefreshCw, ListTree, PlayCircle } from 'lucide-react'
import { client, label, type Workspace } from '../api'
import { go } from '../navigation'
import { Button } from '@/components/ui/button'

import { EventLog } from './EventLog'
import { Turns } from './Turns'
type Props = { workspace: Workspace; item?: string; filter?: string }
export type FeedProps = { workspace: Workspace; query: string; search: string }
export const Activity = ({ workspace, item, filter }: Props) => {
  const [search, setSearch] = useState('')
  const page = item === 'events' ? 'events' : 'turns'
  const query = filter ? '?bot_id=' + encodeURIComponent(filter) : ''
  const refreshing = useIsFetching({ queryKey: [page] }) > 0
  const props = { workspace, query, search: search.trim().toLowerCase() }
  return (
    <>
      <div className="flex items-center gap-3 justify-between">
        <h1>Activity</h1>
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
      </div>
      <p className="mt-2 mb-4 leading-relaxed text-muted-foreground">
        Check what triggered a bot and how it ran. Private messages and replies stay hidden.
      </p>
      <Tabs value={page} onValueChange={(tab) => go('activity', tab, filter ?? '')}>
        <TabsList aria-label="Activity" variant="line">
          {['turns', 'events'].map((tab) => (
            <TabsTrigger key={tab} value={tab}>
              {tab === 'turns' ? <PlayCircle /> : <ListTree />}
              {label(tab)}
            </TabsTrigger>
          ))}
        </TabsList>
        <div className="my-3 flex items-center gap-2 sm:gap-3">
          <SearchInput
            className="max-w-sm"
            aria-label="Search loaded activity"
            placeholder={page === 'turns' ? 'Search turns…' : 'Search events…'}
            value={search}
            onChange={(e) => setSearch(e.target.value)}
          />
          <SelectField
            className="max-w-32 sm:max-w-52"
            aria-label="Filter by bot"
            value={filter || 'all'}
            onValueChange={(value) => go('activity', page, value === 'all' ? '' : value)}
          >
            <SelectItem value="all">All bots</SelectItem>
            {workspace.bots.map((bot) => (
              <SelectItem key={bot.id} value={bot.id}>
                {bot.display_name}
              </SelectItem>
            ))}
          </SelectField>
        </div>
        <TabsContent value="events">
          <EventLog {...props} />
        </TabsContent>
        <TabsContent value="turns">
          <Turns {...props} key={page + query} />
        </TabsContent>
      </Tabs>
    </>
  )
}
