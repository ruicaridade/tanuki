import { useMutation } from '@tanstack/react-query'
import { Button } from '@/components/ui/button'
import { Notice } from '@/ui/Notice'
import { createLink, type TelegramBot } from './api'

export const BotRow = ({ bot }: { bot: TelegramBot }) => {
  const link = useMutation({ mutationFn: () => createLink(bot.name) })
  return (
    <div className="grid gap-3 p-4 sm:px-5">
      <div className="flex flex-wrap items-center gap-3">
        <div className="grid min-w-0 flex-1 gap-1">
          <h3 className="text-sm font-medium wrap-anywhere">{bot.display_name}</h3>
          {bot.username && (
            <a
              className="w-fit text-xs text-muted-foreground hover:underline"
              href={'https://t.me/' + bot.username}
              target="_blank"
              rel="noreferrer"
            >
              @{bot.username}
            </a>
          )}
        </div>
        {bot.username && !link.data && (
          <Button size="sm" variant="outline" disabled={link.isPending} onClick={() => link.mutate()}>
            Link my account
          </Button>
        )}
        {link.data && (
          <Button size="sm" asChild>
            <a href={link.data.url} target="_blank" rel="noreferrer">
              Open Telegram and press Start
            </a>
          </Button>
        )}
      </div>
      {link.data && (
        <p className="text-xs text-muted-foreground">
          The link works once, for 15 minutes. Don’t share it: whoever opens it can act as you.
        </p>
      )}
      {bot.problem && <p className="text-sm text-destructive">Not working: {bot.problem}</p>}
      {link.error && <Notice error={link.error} />}
    </div>
  )
}
