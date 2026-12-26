import { useState } from 'react'
import { KeyRound, Plus } from 'lucide-react'
import { dateTime } from '@/api'
import { Button } from '@/components/ui/button'
import { Notice } from '@/ui/Notice'
import { PageActions } from '@/ui/PageHeader'
import { EmptyState, SettingsCard, SettingsRow, settingsLayout } from '@/ui/Settings'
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
    <div className={settingsLayout}>
      <PageActions>
        <Button size="sm" onClick={() => setCreating(true)}>
          <Plus />
          Create token
        </Button>
      </PageActions>
      <p className="leading-relaxed text-muted-foreground">
        Let Claude Code or another MCP client send messages to your bots and read their replies. It can
        ask a bot for anything you could ask in chat. You choose whether a token can also answer
        approvals.
      </p>
      {query.error && <Notice error={query.error} retry={() => void query.refetch()} />}
      {!tokens.length && (
        <EmptyState icon={<KeyRound aria-hidden />} title="No tokens yet">
          Create one for each agent or computer, so you can revoke them separately.
        </EmptyState>
      )}
      {tokens.length > 0 && (
        <SettingsCard>
          {tokens.map((token) => (
            <SettingsRow
              key={token.id}
              title={token.name}
              description={
                <>
                  Created {dateTime(token.created_at)} · {token.can_approve && 'Can answer approvals · '}
                  {new Date(token.expires_at) < new Date() ? 'Expired' : 'Expires'} {expiry(token)}
                </>
              }
            >
              <Button
                size="sm"
                variant="outline"
                aria-label={'Revoke ' + token.name}
                onClick={() => setRevoking(token)}
              >
                Revoke
              </Button>
            </SettingsRow>
          ))}
        </SettingsCard>
      )}
      {creating && <TokenDialog close={() => setCreating(false)} />}
      {revoking && <RevokeDialog token={revoking} close={() => setRevoking(undefined)} />}
    </div>
  )
}
