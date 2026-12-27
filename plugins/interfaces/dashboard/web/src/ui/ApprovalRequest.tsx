import { useMutation } from '@tanstack/react-query'
import { Button } from '@/components/ui/button'
import { botPath, client, request } from '../api'
import { approvalsKey, type Approval } from '../approvals'
import { Notice } from './Notice'

type Decision = { approved: boolean; always?: boolean }
type Props = { bot: string; approval: Approval; onSettled?: () => unknown }

export const ApprovalRequest = ({ bot, approval, onSettled }: Props) => {
  const review = useMutation({
    mutationFn: (decision: Decision) =>
      request(botPath({ name: bot }) + '/approvals/' + approval.id, 'PUT', decision),
    onSettled: () =>
      Promise.all([
        client.invalidateQueries({ queryKey: approvalsKey }),
        client.invalidateQueries({ queryKey: ['permissions'] }),
        onSettled?.(),
      ]),
  })
  return (
    <div className="grid min-w-0 gap-3">
      {review.error && <Notice error={review.error} />}
      <pre className="max-h-52 overflow-auto rounded-lg border bg-muted p-3 text-xs break-all whitespace-pre-wrap">
        {approval.arguments}
      </pre>
      <div className="flex flex-wrap gap-2">
        <Button size="sm" disabled={review.isPending} onClick={() => review.mutate({ approved: true })}>
          Approve once
        </Button>
        {approval.may_allow && (
          <Button
            size="sm"
            variant="outline"
            disabled={review.isPending}
            onClick={() => review.mutate({ approved: true, always: true })}
          >
            Always allow this tool
          </Button>
        )}
        <Button
          size="sm"
          variant="outline"
          disabled={review.isPending}
          onClick={() => review.mutate({ approved: false })}
        >
          Reject
        </Button>
      </div>
    </div>
  )
}
