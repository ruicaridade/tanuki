import { useMutation } from '@tanstack/react-query'
import { LoaderCircle, RotateCw } from 'lucide-react'
import { Alert } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { Notice } from '../ui/Notice'
import { saveSettings, type SettingsDetail } from './settings'

type Props = Pick<SettingsDetail, 'problems'> & { state: SettingsDetail['restart'] }

export const RestartBar = ({ state, problems }: Props) => {
  const restart = useMutation({
    mutationFn: () => saveSettings('/restart', 'POST'),
  })
  if (state === 'current' && !problems.length) {
    return null
  }
  return (
    <div className="sticky top-0 z-10 grid gap-3 bg-background py-2">
      {problems.map((problem) => (
        <Notice key={problem} error={new Error(problem)} />
      ))}
      <Alert className="flex items-center justify-between gap-3 rounded-lg px-3 py-2">
        {state === 'restarting' ? (
          <span className="flex items-center gap-2">
            <LoaderCircle aria-hidden className="size-4 animate-spin" />
            Restarting once the running turns finish…
          </span>
        ) : (
          <>
            {state === 'needed'
              ? 'Restart Tanuki to apply your changes.'
              : 'Restart Tanuki to try again.'}
            <Button size="sm" disabled={restart.isPending} onClick={() => restart.mutate()}>
              <RotateCw />
              Restart
            </Button>
          </>
        )}
      </Alert>
      {restart.error && <Notice error={restart.error} />}
    </div>
  )
}
