import { useMutation } from '@tanstack/react-query'
import type { Bot } from '@/api'
import { Button } from '@/components/ui/button'
import { Dialog } from '@/ui/Dialog'
import { Notice } from '@/ui/Notice'
import { change } from './api'

export const ResetDialog = ({ bot, close }: { bot: Bot; close: () => void }) => {
  const reset = useMutation({ mutationFn: () => change(bot, '/reset', 'POST'), onSuccess: close })
  return (
    <Dialog title="Reset computer" onClose={close}>
      <div className="grid gap-5 text-sm leading-relaxed">
        <p>
          This erases every file on {bot.display_name}&apos;s computer, stops what it is running and
          signs Codex out. The next command starts with an empty disk. It can&apos;t be undone.
        </p>
        {reset.error && <Notice error={reset.error} />}
        <div className="flex justify-end gap-2">
          <Button variant="ghost" onClick={close}>
            Cancel
          </Button>
          <Button variant="destructive" disabled={reset.isPending} onClick={() => reset.mutate()}>
            Erase and reset
          </Button>
        </div>
      </div>
    </Dialog>
  )
}
