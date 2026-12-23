import { Send } from 'lucide-react'
import { Card } from '@/components/ui/card'
import { Notice } from '@/ui/Notice'
import { AccountRow } from './AccountRow'
import { useTelegram } from './api'
import { BotRow } from './BotRow'
import { PageSkeleton } from './PageSkeleton'

export const Telegram = () => {
  const query = useTelegram()
  const refetch = () => void query.refetch()
  if (!query.data) {
    return query.error ? <Notice error={query.error} retry={refetch} /> : <PageSkeleton />
  }
  const { bots, accounts } = query.data
  return (
    <div className="mx-auto grid max-w-4xl grid-cols-1 gap-6">
      <h1>Telegram</h1>
      <p className="text-muted-foreground">
        Talk to your bots in Telegram. Link your Telegram account once, and every bot here knows it’s
        you.
      </p>
      {query.error && <Notice error={query.error} retry={refetch} />}
      {!bots.length && (
        <Card className="items-center gap-2 border-dashed px-5 py-10 text-center shadow-none">
          <Send className="size-6 text-muted-foreground" aria-hidden />
          <p className="font-medium">No bots in Telegram yet</p>
          <p className="max-w-sm text-sm text-muted-foreground">
            An admin adds a Telegram connection with a token from @BotFather and assigns it to a bot.
          </p>
        </Card>
      )}
      {bots.length > 0 && (
        <Card className="gap-0 divide-y py-0 shadow-xs">
          {bots.map((bot) => (
            <BotRow key={bot.name} bot={bot} />
          ))}
        </Card>
      )}
      {accounts.length > 0 && (
        <section className="grid gap-3">
          <h2>Your accounts</h2>
          <Card className="gap-0 divide-y py-0 shadow-xs">
            {accounts.map((account) => (
              <AccountRow key={account.telegram_id} account={account} />
            ))}
          </Card>
        </section>
      )}
    </div>
  )
}
