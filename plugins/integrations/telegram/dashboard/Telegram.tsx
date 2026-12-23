import { Card } from '@/components/ui/card'
import { CardSkeleton } from '@/ui/Loading'
import { Notice } from '@/ui/Notice'
import { AccountRow } from './AccountRow'
import { useTelegram } from './api'
import { BotRow } from './BotRow'

export const Telegram = () => {
  const query = useTelegram()
  const refetch = () => void query.refetch()
  if (!query.data) {
    return query.error ? (
      <Notice error={query.error} retry={refetch} />
    ) : (
      <CardSkeleton label="Telegram" count={1} />
    )
  }
  const { bots, accounts } = query.data
  return (
    <>
      {query.error && <Notice error={query.error} retry={refetch} />}
      {!bots.length && (
        <Card className="border-dashed px-5 py-6 text-sm text-muted-foreground shadow-none">
          No bots in Telegram yet. An admin adds a Telegram connection with a token from @BotFather and
          assigns it to a bot.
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
          <h3 className="text-sm font-medium">Your accounts</h3>
          <Card className="gap-0 divide-y py-0 shadow-xs">
            {accounts.map((account) => (
              <AccountRow key={account.telegram_id} account={account} />
            ))}
          </Card>
        </section>
      )}
    </>
  )
}
