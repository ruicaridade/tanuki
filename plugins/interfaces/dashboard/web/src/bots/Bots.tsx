import { Suspense, useState } from 'react'
import { ListPageSkeleton } from '@/PageSkeleton'
import type { Workspace } from '../api'
import type { BotFilter } from './BotList'
import { BotSkeleton } from './BotSkeleton'
import { list, panel } from './panels'
import type { ProfileDraft } from './Profile'

export type Drafts = Record<string, ProfileDraft | undefined>
type Props = { workspace: Workspace; item?: string; action?: string }
export const Bots = ({ workspace, item, action }: Props) => {
  const [filter, setFilter] = useState<BotFilter>({ search: '', role: 'all' })
  const [drafts, setDrafts] = useState<Drafts>({})
  const creating = action === 'create'
  if (item || creating) {
    const active = creating ? undefined : workspace.bots.find((bot) => bot.name === item)
    const draftKey = active?.id ?? 'create'
    return (
      <Suspense fallback={<BotSkeleton action={action} />}>
        <panel.component
          key={draftKey}
          bot={active}
          workspace={workspace}
          action={creating ? 'create' : (action ?? 'profile')}
          draft={drafts[draftKey]}
          onChange={(draft) => setDrafts((existing) => ({ ...existing, [draftKey]: draft }))}
        />
      </Suspense>
    )
  }

  return (
    <Suspense fallback={<ListPageSkeleton label="bots" />}>
      <list.component workspace={workspace} drafts={drafts} filter={filter} onFilter={setFilter} />
    </Suspense>
  )
}
