import { useState } from 'react'
import { useMutation, useQuery } from '@tanstack/react-query'
import { ExternalLink } from 'lucide-react'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { botPath, dateTime, request, type Bot } from '../api'
import { Notice } from '../ui/Notice'

type Status = 'signed_out' | 'signing_in' | 'signed_in' | 'signing_out'

type BotAccount = {
  kind: { name: string; methods: { id: string; name: string; description: string }[] } | null
  status: Status
  changed_at: string | null
  sign_in: { link: string; code: string | null; wants_code: boolean } | null
  problem: string | null
  can_edit: boolean
}

const statuses: Record<Status, string> = {
  signed_out: 'Not signed in',
  signing_in: 'Signing in',
  signed_in: 'Signed in',
  signing_out: 'Signing out',
}

export const Account = ({ bot, runtime }: { bot: Bot; runtime: string }) => {
  const [code, setCode] = useState('')
  const url = '/plugins/' + encodeURIComponent(runtime) + botPath(bot) + '/account'
  const query = useQuery({
    queryKey: ['account', runtime, bot.name],
    queryFn: () => request<BotAccount>(url),
    refetchInterval: ({ state: { data } }) =>
      data?.status === 'signing_in' || data?.status === 'signing_out' ? 2_000 : 10_000,
  })
  const change = useMutation({
    mutationFn: ({ method, body }: { method: string; body?: unknown }) =>
      request<void>(url, method, body),
    onSuccess: async () => {
      setCode('')
      await query.refetch()
    },
  })
  const account = query.data
  const kind = account?.kind

  if (!account || !kind) {
    return null
  }

  const { sign_in: step, status } = account
  const answer = () => change.mutate({ method: 'PUT', body: { code: code.trim() } })

  return (
    <section className="grid gap-4 border-t pt-5">
      <div className="flex flex-wrap items-center gap-3">
        <h3 className="font-semibold">{kind.name} account</h3>
        <Badge variant={status === 'signed_in' ? 'default' : 'secondary'}>{statuses[status]}</Badge>
        {status === 'signed_in' && account.changed_at && (
          <span className="text-xs text-muted-foreground">since {dateTime(account.changed_at)}</span>
        )}
      </div>
      <p className="text-sm leading-relaxed text-muted-foreground">
        {bot.display_name} uses its own {kind.name} account. The login stays on the worker, and no other
        bot can use it.
      </p>
      {account.problem && (
        <p role="alert" className="text-sm text-destructive">
          {account.problem}
        </p>
      )}
      {account.can_edit && status === 'signed_out' && (
        <div className="grid gap-3">
          {kind.methods.map((method) => (
            <div key={method.id} className="flex flex-wrap items-center gap-3">
              <Button
                type="button"
                size="sm"
                variant="outline"
                disabled={change.isPending}
                onClick={() => change.mutate({ method: 'POST', body: { method: method.id } })}
              >
                {method.name}
              </Button>
              <span className="text-sm text-muted-foreground">{method.description}</span>
            </div>
          ))}
        </div>
      )}
      {account.can_edit && status === 'signing_in' && (
        <div className="grid gap-3 rounded-xl border bg-card p-4 text-sm">
          {step ? (
            <>
              <Button asChild size="sm" className="justify-self-start">
                <a href={step.link} target="_blank" rel="noopener noreferrer">
                  <ExternalLink />
                  Open the sign-in page
                </a>
              </Button>
              {step.code && (
                <p>
                  Enter this code there: <code className="font-semibold select-all">{step.code}</code>
                </p>
              )}
              {!step.code && !step.wants_code && <p role="status">Finishing the sign-in…</p>}
              {step.wants_code && (
                <div className="flex gap-2">
                  <Input
                    autoComplete="off"
                    aria-label="Code from the sign-in page"
                    placeholder="Paste the code you get there"
                    value={code}
                    onChange={(event) => setCode(event.target.value)}
                    onKeyDown={(event) => {
                      if (event.key === 'Enter') {
                        event.preventDefault()
                        answer()
                      }
                    }}
                  />
                  <Button type="button" disabled={!code.trim() || change.isPending} onClick={answer}>
                    Continue
                  </Button>
                </div>
              )}
            </>
          ) : (
            <p role="status">Waiting for a worker to start the sign-in…</p>
          )}
        </div>
      )}
      {account.can_edit && (status === 'signed_in' || status === 'signing_in') && (
        <Button
          type="button"
          size="sm"
          variant="outline"
          className="justify-self-start"
          disabled={change.isPending}
          onClick={() => change.mutate({ method: 'DELETE' })}
        >
          {status === 'signed_in' ? 'Sign out' : 'Cancel'}
        </Button>
      )}
      {change.error && <Notice error={change.error} />}
    </section>
  )
}
