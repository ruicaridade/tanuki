import { useState } from 'react'
import { useMutation } from '@tanstack/react-query'
import { dateTime, type Bot } from '@/api'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Notice } from '@/ui/Notice'
import { change, type Agent, type Computer, type Login } from './api'

type Props = { bot: Bot; computer: Computer }

export const Logins = ({ bot, computer }: Props) => {
  const [token, setToken] = useState('')
  const action = useMutation({
    mutationFn: ({ agent, method, body }: { agent: Agent; method: string; body?: unknown }) =>
      change(bot, '/logins/' + agent, method, body),
    onSuccess: () => setToken(''),
  })
  const find = (agent: Agent) => computer.logins.find((login) => login.agent === agent)
  const claude = find('claude')
  const codex = find('codex')

  if (!computer.can_edit && !computer.logins.length) {
    return null
  }

  return (
    <section className="grid gap-4 border-t pt-6">
      <div>
        <h3 className="font-semibold">Logins</h3>
        <p className="mt-1 text-sm leading-relaxed text-muted-foreground">
          Claude Code and Codex run in this computer with their own login. The bot can read a login that
          is here, so use one only on a bot you trust with it. It never reaches another bot.
        </p>
      </div>
      <article className="grid gap-3 rounded-xl border bg-card p-4">
        <Heading title="Claude Code" login={claude} />
        {computer.can_edit && (
          <>
            <p className="text-sm text-muted-foreground">
              Run <code>claude setup-token</code> on your machine and paste the token. It lasts a year.
            </p>
            <form
              className="flex gap-2"
              onSubmit={(event) => {
                event.preventDefault()
                action.mutate({ agent: 'claude', method: 'PUT', body: { token: token.trim() } })
              }}
            >
              <Input
                type="password"
                autoComplete="off"
                aria-label="Claude Code token"
                placeholder={claude ? 'New token' : 'Token'}
                value={token}
                onChange={(event) => setToken(event.target.value)}
              />
              <Button disabled={!token.trim() || action.isPending}>Save</Button>
            </form>
            {claude && (
              <Button
                size="sm"
                variant="outline"
                className="justify-self-start"
                disabled={action.isPending}
                onClick={() => action.mutate({ agent: 'claude', method: 'DELETE' })}
              >
                Sign out
              </Button>
            )}
          </>
        )}
      </article>
      <article className="grid gap-3 rounded-xl border bg-card p-4">
        <Heading title="Codex" login={codex} />
        {codex && !codex.signed_in && (
          <pre className="overflow-x-auto rounded-lg bg-muted p-3 text-xs whitespace-pre-wrap wrap-anywhere">
            {codex.instructions ?? 'Starting the computer. The code to sign in with appears here.'}
          </pre>
        )}
        {computer.can_edit && (
          <>
            <div className="flex flex-wrap gap-2">
              {(!codex || codex.signed_in) && (
                <Button
                  size="sm"
                  variant={codex ? 'outline' : 'default'}
                  disabled={action.isPending}
                  onClick={() => action.mutate({ agent: 'codex', method: 'POST' })}
                >
                  {codex ? 'Sign in again' : 'Sign in with ChatGPT'}
                </Button>
              )}
              {codex && (
                <Button
                  size="sm"
                  variant="outline"
                  disabled={action.isPending}
                  onClick={() => action.mutate({ agent: 'codex', method: 'DELETE' })}
                >
                  {codex.signed_in ? 'Forget login' : 'Cancel'}
                </Button>
              )}
            </div>
            <p className="text-sm text-muted-foreground">
              Codex keeps its login on the computer&apos;s disk. Forgetting it stops Codex from being
              used here. Resetting the computer erases it.
            </p>
          </>
        )}
      </article>
      {action.error && <Notice error={action.error} />}
    </section>
  )
}

const Heading = ({ title, login }: { title: string; login?: Login }) => (
  <div className="flex flex-wrap items-baseline justify-between gap-2">
    <h4 className="font-medium">{title}</h4>
    <span className="text-xs text-muted-foreground">
      {!login
        ? 'Not signed in'
        : login.signed_in
          ? 'Signed in ' + dateTime(login.changed_at)
          : 'Waiting for you to sign in'}
    </span>
  </div>
)
