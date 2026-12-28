import { Label } from '@/components/ui/label'
import { Input } from '@/components/ui/input'
import { useState } from 'react'
import { useQuery } from '@tanstack/react-query'
import { ArrowRight } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Notice } from './ui/Notice'
import { client, keys, setToken } from './api'
import { SignInScene } from './SignInScene'
export const SignIn = ({ pending, error }: { pending: boolean; error: Error | null }) => {
  const options = useQuery({
    queryKey: ['sso'],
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
    <SignInScene>
      <h1 className="font-display text-3xl font-bold">Sign in to Tanuki</h1>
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
            <summary className="text-sm text-muted-foreground">Use an access token</summary>
            <div className="mt-4">{secret}</div>
          </details>
        </>
      ) : (
        secret
      )}
      {(problem || (attempted && error)) && <Notice error={problem ?? error} />}
    </SignInScene>
  )
}
