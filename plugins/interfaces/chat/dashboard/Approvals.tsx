import { dateTime, label } from '@/api'
import type { WaitingApproval } from '@/approvals'
import { ApprovalRequest } from '@/ui/ApprovalRequest'
import { Notice } from '@/ui/Notice'

type Props = { approvals: WaitingApproval[]; onSettled: () => unknown }

export const Approvals = ({ approvals, onSettled }: Props) => (
  <div className="my-4 grid gap-3">
    {approvals.map(({ bot, bot_display_name, request_id, approval }) =>
      approval ? (
        <section key={approval.id} className="grid min-w-0 gap-3 rounded-xl border bg-card p-4">
          <div>
            <h3 className="font-semibold wrap-anywhere">
              {bot_display_name}: {label(approval.tool)}
            </h3>
            <p className="text-sm text-muted-foreground">
              Waiting for approval until {dateTime(approval.expires_at)}
            </p>
          </div>
          <ApprovalRequest bot={bot} approval={approval} onSettled={onSettled} />
        </section>
      ) : (
        <Notice key={request_id}>
          {bot_display_name} waits for one of its owners to approve a tool.
        </Notice>
      ),
    )}
  </div>
)
