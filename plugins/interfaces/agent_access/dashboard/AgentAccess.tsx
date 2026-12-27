import { lazy, Suspense, useState } from 'react'
import { useQuery } from '@tanstack/react-query'
import { KeyRound, Plus } from 'lucide-react'
import { dateTime } from '@/api'
import { Button } from '@/components/ui/button'
import { Notice } from '@/ui/Notice'
import { PageActions } from '@/ui/PageHeader'
import { EmptyState, SettingsCard, SettingsRow } from '@/ui/Settings'
import { settingsLayout } from '@/ui/settingsLayout'
import { expiry, tokensQuery, type AgentToken } from './api'
import { PageSkeleton } from './PageSkeleton'

const RevokeDialog = lazy(() => import('./RevokeDialog').then((m) => ({ default: m.RevokeDialog })))
const TokenDialog = lazy(() => import('./TokenDialog').then((m) => ({ default: m.TokenDialog })))

export const AgentAccess = () => {
  const [creating, setCreating] = useState(false)
  const [revoking, setRevoking] = useState<AgentToken>()
  const query = useQuery(tokensQuery)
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
        Let Claude Code or another MCP client talk to your bots as you.
      </p>
      {query.error && <Notice error={query.error} retry={() => void query.refetch()} />}
      {!tokens.length && (
        <EmptyState icon={<KeyRound aria-hidden />} title="No tokens yet">
          Create one for each agent.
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
      <Suspense>
        {creating && <TokenDialog close={() => setCreating(false)} />}
        {revoking && <RevokeDialog token={revoking} close={() => setRevoking(undefined)} />}
      </Suspense>
    </div>
  )
}
