import { useState } from 'react'
import { KeyRound, Plus } from 'lucide-react'
import { dateTime } from '@/api'
import { Button } from '@/components/ui/button'
import { Card } from '@/components/ui/card'
import { Notice } from '@/ui/Notice'
import { expiry, useAgentTokens, type AgentToken } from './api'
import { PageSkeleton } from './PageSkeleton'
import { RevokeDialog } from './RevokeDialog'
import { TokenDialog } from './TokenDialog'

export const AgentAccess = () => {
  const [creating, setCreating] = useState(false)
  const [revoking, setRevoking] = useState<AgentToken>()
  const query = useAgentTokens()
  const tokens = query.data
  if (!tokens) {
    return query.error ? (
      <Notice error={query.error} retry={() => void query.refetch()} />
    ) : (
      <PageSkeleton />
    )
  }
  return (
    <div className="mx-auto grid max-w-4xl grid-cols-1 gap-6">
      <header className="flex flex-wrap items-center justify-between gap-3">
        <h1>Agent access</h1>
        <Button onClick={() => setCreating(true)}>
          <Plus />
          Create token
        </Button>
      </header>
      <p className="text-muted-foreground">
        Let Claude Code or another MCP client send messages to your bots and read their replies. It can
        ask a bot for anything you could ask in chat. You choose whether a token can also answer
        approvals.
      </p>
      {query.error && <Notice error={query.error} retry={() => void query.refetch()} />}
      {!tokens.length && (
        <Card className="items-center gap-2 border-dashed px-5 py-10 text-center shadow-none">
          <KeyRound className="size-6 text-muted-foreground" aria-hidden />
          <p className="font-medium">No tokens yet</p>
          <p className="max-w-sm text-sm text-muted-foreground">
            Create one for each agent or computer, so you can revoke them separately.
          </p>
        </Card>
      )}
      {tokens.length > 0 && (
        <Card className="gap-0 divide-y py-0 shadow-xs">
          {tokens.map((token) => (
            <div key={token.id} className="flex items-center gap-3 p-4 sm:px-5">
              <div className="grid min-w-0 flex-1 gap-1">
                <h2 className="text-sm font-medium wrap-anywhere">{token.name}</h2>
                <p className="text-xs text-muted-foreground">
                  Created {dateTime(token.created_at)} · {token.can_approve && 'Can answer approvals · '}
                  {new Date(token.expires_at) < new Date() ? 'Expired' : 'Expires'} {expiry(token)}
                </p>
              </div>
              <Button
                size="sm"
                variant="outline"
                aria-label={'Revoke ' + token.name}
                onClick={() => setRevoking(token)}
              >
                Revoke
              </Button>
            </div>
          ))}
        </Card>
      )}
      {creating && <TokenDialog close={() => setCreating(false)} />}
      {revoking && <RevokeDialog token={revoking} close={() => setRevoking(undefined)} />}
    </div>
  )
}
