import { useMutation } from '@tanstack/react-query'
import { dateTime } from '@/api'
import { Button } from '@/components/ui/button'
import { Notice } from '@/ui/Notice'
import { unlink, type TelegramAccount } from './api'

export const AccountRow = ({ account }: { account: TelegramAccount }) => {
  const remove = useMutation({ mutationFn: () => unlink(account.telegram_id) })
  return (
    <div className="grid gap-3 px-4 py-3">
      <div className="flex items-center gap-3">
        <div className="grid min-w-0 flex-1 gap-0.5">
          <h4 className="text-sm font-medium wrap-anywhere">{account.name}</h4>
          <p className="text-xs text-muted-foreground">Linked {dateTime(account.linked_at)}</p>
        </div>
        <Button
          size="sm"
          variant="outline"
          aria-label={'Unlink ' + account.name}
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
