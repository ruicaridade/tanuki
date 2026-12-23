import { useMutation } from '@tanstack/react-query'
import { dateTime } from '@/api'
import { Button } from '@/components/ui/button'
import { Notice } from '@/ui/Notice'
import { unlink, type ImessageAccount } from './api'

export const AccountRow = ({ account }: { account: ImessageAccount }) => {
  const remove = useMutation({ mutationFn: () => unlink(account.handle) })
  return (
    <div className="grid gap-3 p-4 sm:px-5">
      <div className="flex items-center gap-3">
        <div className="grid min-w-0 flex-1 gap-1">
          <h4 className="text-sm font-medium wrap-anywhere">{account.handle}</h4>
          <p className="text-xs text-muted-foreground">Linked {dateTime(account.linked_at)}</p>
        </div>
        <Button
          size="sm"
          variant="outline"
          aria-label={'Unlink ' + account.handle}
          disabled={remove.isPending}
          onClick={() => remove.mutate()}
        >
          Unlink
        </Button>
      </div>
      {remove.error && <Notice error={remove.error} />}
    </div>
  )
}
