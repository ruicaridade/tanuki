import { useQuery } from '@tanstack/react-query'
import type { Workspace } from '../api'
import { approvalsQuery } from '../approvals'
import { conversationPaths, pagesFor } from '../extensions/registry'
import { href } from '../navigation'
import { Notice } from '../ui/Notice'
import { RowGroup, RowsSkeleton } from '../ui/Rows'
import { ApprovalRow } from './ApprovalRow'
import { StatusRow } from './StatusRow'
import { statusesQuery } from './statuses'

export const Home = ({ workspace }: { workspace: Workspace }) => {
  const approvals = useQuery(approvalsQuery)
  const statuses = useQuery(statusesQuery)
  if (approvals.isPending || statuses.isPending) {
    return <RowsSkeleton label="what needs you" count={3} />
  }
  const failed = [approvals, statuses].filter((query) => !query.data)
  const paths = conversationPaths(pagesFor(workspace))
  const botOf = (name: string) => workspace.bots.find((bot) => bot.name === name)
  return (
    <div className="pb-6">
      {failed.length > 0 && (
        <div className="p-4">
          <Notice
            error={failed[0]?.error}
            retry={() => failed.forEach((query) => void query.refetch())}
          />
        </div>
      )}
      {!!approvals.data?.length && (
        <RowGroup title="Approvals" count={approvals.data.length}>
          {approvals.data.map(
            ({ bot, bot_display_name, approval }) =>
              approval && (
                <ApprovalRow
                  key={approval.id}
                  bot={botOf(bot)}
                  name={bot}
                  displayName={bot_display_name}
                  approval={approval}
                />
              ),
          )}
        </RowGroup>
      )}
      {!!statuses.data?.length && (
        <RowGroup title="Bots">
          {statuses.data.map((status) => {
            const bot = botOf(status.bot)
            return (
              bot && (
                <StatusRow key={bot.id} bot={bot} status={status} href={href(...paths.bot(bot.name))} />
              )
            )
          })}
        </RowGroup>
      )}
      {approvals.data?.length === 0 && statuses.data?.length === 0 && (
        <Notice>Nothing needs you right now.</Notice>
      )}
    </div>
  )
}
