import { Card } from '@/components/ui/card'
import { Label } from '@/components/ui/label'
import { Input } from '@/components/ui/input'
import { useState } from 'react'
import { useQuery } from '@tanstack/react-query'
import { ArrowRight } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Notice } from './ui/Notice'
import { client, keys, setToken } from './api'
import mark from './mark.svg'
export const SignIn = ({
  pending,
  error,
  oidc,
}: {
  oidc: boolean
  pending: boolean
  error: Error | null
}) => {
  const options = useQuery({
    queryKey: ['sso'],
    enabled: oidc,
    queryFn: async () => {
      const auth = await import('./auth')
      return auth.settings()
    },
    retry: false,
  })
  const [problem, setProblem] = useState<Error | null>(null)
  const [attempted, setAttempted] = useState(false)
  const secret = (
    <form
      className="grid gap-4"
      onSubmit={(e) => {
        e.preventDefault()
        setToken(String(new FormData(e.currentTarget).get('token')).trim())
        setAttempted(true)
        void client.invalidateQueries({ queryKey: keys.workspace })
      }}
    >
      <Label>
        Access token
        <Input
          type="password"
          name="token"
          required
          autoComplete="off"
          placeholder="Paste your Tanuki token"
        />
      </Label>
      <Button disabled={pending}>
        Sign in <ArrowRight />
      </Button>
      <p className="text-xs text-muted-foreground">
        Your token stays in this tab until you reload or sign out.
      </p>
    </form>
  )
  return (
    <main className="grid min-h-dvh place-items-center p-5">
      <Card className="w-full max-w-sm shadow-xl gap-0 p-0 overflow-hidden">
        <div className="h-32 bg-primary bg-[url('./landscape.svg')] bg-cover bg-right bg-blend-luminosity" />
        <div className="p-7 grid gap-5">
          <img
            src={mark}
            width="68"
            height="68"
            className="-mt-17 rounded-2xl bg-card border p-1"
            alt=""
          />
          <h1 className="text-2xl font-semibold tracking-tight">Sign in to Tanuki</h1>
          {options.data ? (
            <>
              <Button
                onClick={async () => {
                  try {
                    if (options.data) {
                      await (await import('./auth')).login(options.data)
                    }
                  } catch {
                    setProblem(new Error('Could not start single sign-on.'))
                  }
                }}
              >
                Continue with single sign-on <ArrowRight />
              </Button>
              <details>
                <summary className="text-sm mb-4">Use an access token</summary>
                {secret}
              </details>
            </>
          ) : (
            secret
          )}
          {(problem || (attempted && error)) && <Notice error={problem ?? error} />}
        </div>
      </Card>
    </main>
  )
}
