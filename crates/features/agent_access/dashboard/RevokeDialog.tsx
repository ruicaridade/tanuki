import { useMutation } from '@tanstack/react-query'
import { Button } from '@/components/ui/button'
import { Dialog } from '@/ui/Dialog'
import { Notice } from '@/ui/Notice'
import { reload, revokeToken, type AgentToken } from './api'

export const RevokeDialog = ({ token, close }: { token: AgentToken; close: () => void }) => {
  const revoke = useMutation({
    mutationFn: () => revokeToken(token.id),
    onSuccess: async () => {
      await reload()
      close()
    },
  })
  return (
    <Dialog title="Revoke token" onClose={close}>
      <div className="grid gap-5 text-sm">
        <p>
          Revoke <strong className="wrap-anywhere">{token.name}</strong>? Agents that use it lose access
          to your bots right away.
        </p>
        {revoke.error && <Notice error={revoke.error} />}
        <div className="flex justify-end gap-2">
          <Button variant="ghost" onClick={close}>
            Cancel
          </Button>
          <Button variant="destructive" disabled={revoke.isPending} onClick={() => revoke.mutate()}>
            Revoke token
          </Button>
        </div>
      </div>
    </Dialog>
  )
}
