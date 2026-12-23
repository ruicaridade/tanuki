import { Card } from '@/components/ui/card'
import { CardSkeleton } from '@/ui/Loading'
import { Notice } from '@/ui/Notice'
import { AccountRow } from './AccountRow'
import { useImessage } from './api'
import { BotRow } from './BotRow'

export const Imessage = () => {
  const query = useImessage()
  const refetch = () => void query.refetch()
  if (!query.data) {
    return query.error ? (
      <Notice error={query.error} retry={refetch} />
    ) : (
      <CardSkeleton label="iMessage" count={1} />
    )
  }
  const { bots, accounts } = query.data
  return (
    <>
      {query.error && <Notice error={query.error} retry={refetch} />}
      {!bots.length && (
        <Card className="border-dashed px-5 py-6 text-sm text-muted-foreground shadow-none">
          No bots in iMessage yet. An admin adds an iMessage connection with a Photon project key and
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
          <h3 className="text-sm font-medium">Your numbers and emails</h3>
          <Card className="gap-0 divide-y py-0 shadow-xs">
            {accounts.map((account) => (
              <AccountRow key={account.handle} account={account} />
            ))}
          </Card>
        </section>
      )}
    </>
  )
}
