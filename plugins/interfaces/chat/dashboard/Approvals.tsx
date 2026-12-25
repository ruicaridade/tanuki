import { useMutation } from '@tanstack/react-query'
import { dateTime, label, request } from '@/api'
import { Button } from '@/components/ui/button'
import { Notice } from '@/ui/Notice'
import type { WaitingApproval } from './threads'

type Decision = { bot: string; id: string; approved: boolean; always?: boolean }
type Props = { approvals: WaitingApproval[]; onSettled: () => void }

export const Approvals = ({ approvals, onSettled }: Props) => {
  const review = useMutation({
    mutationFn: ({ bot, id, approved, always = false }: Decision) =>
      request('/bots/' + encodeURIComponent(bot) + '/approvals/' + encodeURIComponent(id), 'PUT', {
        approved,
        always,
      }),
    onSettled,
  })
  return (
    <div className="my-4 grid gap-3">
      {review.error && <Notice error={review.error} />}
      {approvals.map(({ bot, bot_display_name, request_id, approval }) =>
        approval ? (
          <section key={approval.id} className="grid min-w-0 gap-3 rounded-xl border bg-sidebar p-4">
            <div>
              <h3 className="font-semibold wrap-anywhere">
                {bot_display_name}: {label(approval.tool)}
              </h3>
              <p className="text-sm text-muted-foreground">
                Waiting for approval until {dateTime(approval.expires_at)}
              </p>
            </div>
            <pre className="max-h-52 overflow-auto rounded-lg border bg-card p-3 text-xs break-all whitespace-pre-wrap">
              {approval.arguments}
            </pre>
            <div className="flex flex-wrap gap-2">
              <Button
                size="sm"
                disabled={review.isPending}
                onClick={() => review.mutate({ bot, id: approval.id, approved: true })}
              >
                Approve once
              </Button>
              {approval.may_allow && (
                <Button
                  size="sm"
                  variant="outline"
                  disabled={review.isPending}
                  onClick={() => review.mutate({ bot, id: approval.id, approved: true, always: true })}
                >
                  Always allow this tool
                </Button>
              )}
              <Button
                size="sm"
                variant="outline"
                disabled={review.isPending}
                onClick={() => review.mutate({ bot, id: approval.id, approved: false })}
              >
                Reject
              </Button>
            </div>
          </section>
        ) : (
          <Notice key={request_id}>
            {bot_display_name} waits for one of its owners to approve a tool.
          </Notice>
        ),
      )}
    </div>
  )
}
