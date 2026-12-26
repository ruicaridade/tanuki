import { CardSkeleton } from '@/ui/Loading'
import { Notice } from '@/ui/Notice'
import { SettingsCard } from '@/ui/Settings'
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
        <p className="rounded-xl border border-dashed px-4 py-5 leading-relaxed text-muted-foreground">
          No bots in Telegram yet. An admin adds a Telegram connection with a token from @BotFather and
          assigns it to a bot.
        </p>
      )}
      {bots.length > 0 && (
        <SettingsCard>
          {bots.map((bot) => (
            <BotRow key={bot.name} bot={bot} />
          ))}
        </SettingsCard>
      )}
      {accounts.length > 0 && (
        <section className="grid gap-3">
          <h3 className="text-sm font-medium">Your accounts</h3>
          <SettingsCard>
            {accounts.map((account) => (
              <AccountRow key={account.telegram_id} account={account} />
            ))}
          </SettingsCard>
        </section>
      )}
    </>
  )
}
