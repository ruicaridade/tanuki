import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs'
import { NativeSelect } from '@/components/ui/native-select'
import { SearchInput } from '@/ui/SearchInput'
import { useState } from 'react'
import { RefreshCw } from 'lucide-react'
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
  const props = { workspace, query, search: search.trim().toLowerCase() }
  return (
    <>
      <div className="flex items-center gap-3 justify-between">
        <h1>Activity</h1>
        <Button variant="outline" size="sm" onClick={() => void client.invalidateQueries()}>
          <RefreshCw />
          Refresh
        </Button>
      </div>
      <p className="mt-2 mb-6 leading-relaxed text-muted-foreground">
        Inspect triggers, timing and usage. Private messages and bot replies stay out of this log.
      </p>
      <Tabs value={page} onValueChange={(tab) => go('activity', tab, filter ?? '')}>
        <TabsList aria-label="Activity">
          {['turns', 'events'].map((tab) => (
            <TabsTrigger key={tab} className="px-5" value={tab}>
              {label(tab)}
            </TabsTrigger>
          ))}
        </TabsList>
        <div className="my-3 flex items-center justify-between gap-2 sm:gap-4">
          <SearchInput
            className="max-w-sm"
            aria-label="Search loaded activity"
            placeholder="Search recent activity…"
            value={search}
            onChange={(e) => setSearch(e.target.value)}
          />
          <NativeSelect
            wrapperClassName="max-w-32 sm:max-w-52"
            aria-label="Filter by bot"
            value={filter ?? ''}
            onChange={(e) => go('activity', page, e.target.value)}
          >
            <option value="">All bots</option>
            {workspace.bots.map((bot) => (
              <option key={bot.id} value={bot.id}>
                {bot.display_name}
              </option>
            ))}
          </NativeSelect>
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
