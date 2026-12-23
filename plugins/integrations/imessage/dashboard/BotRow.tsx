import { useState } from 'react'
import { useMutation } from '@tanstack/react-query'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { createLink, type ImessageBot } from './api'
import { LinkSteps } from './LinkSteps'

export const BotRow = ({ bot }: { bot: ImessageBot }) => {
  const [handle, setHandle] = useState('')
  const link = useMutation({ mutationFn: () => createLink(bot.name, handle.trim()) })
  return (
    <div className="grid gap-3 p-4 sm:px-5">
      <h3 className="text-sm font-medium wrap-anywhere">{bot.display_name}</h3>
      {bot.problem && <p className="text-sm text-destructive">Not working: {bot.problem}</p>}
      {bot.ready && !link.data && (
        <form
          className="flex flex-wrap gap-2"
          onSubmit={(event) => {
            event.preventDefault()
            link.mutate()
          }}
        >
          <Input
            className="min-w-0 flex-1"
            aria-label={'Your iMessage number or email for ' + bot.display_name}
            placeholder="+351912345678 or your Apple Account email"
            value={handle}
            onChange={(event) => setHandle(event.target.value)}
          />
          <Button type="submit" variant="outline" disabled={link.isPending || !handle.trim()}>
            Get a number
          </Button>
        </form>
      )}
      {link.data && <LinkSteps link={link.data} />}
      {link.error && <p className="text-sm text-destructive">{link.error.message}</p>}
    </div>
  )
}
