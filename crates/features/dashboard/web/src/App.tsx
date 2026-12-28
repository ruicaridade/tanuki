import { WorkspaceContext } from './extensions/context'
import { WorkspaceSkeleton } from './WorkspaceSkeleton'
import { Skeleton } from '@/components/ui/skeleton'
import { Loading } from '@/ui/Loading'
import { createRoot } from 'react-dom/client'
import { lazy, Suspense, useEffect } from 'react'
import { QueryClientProvider, useQuery } from '@tanstack/react-query'
import { ApiError, client, hasToken } from './api'
import { Notice } from './ui/Notice'
import { Shell } from './Shell'
import { canResume, returningFromSignIn } from './signInReturn'
import { SignInScene } from './SignInScene'
import { audience, workspaceQuery } from './workspace'

const SignIn = lazy(() => import('./SignIn').then((m) => ({ default: m.SignIn })))

const App = () => {
  const workspace = useQuery(workspaceQuery)
  const unauthorized = workspace.error instanceof ApiError && workspace.error.status === 401
  useEffect(() => {
    if (unauthorized) {
      client.removeQueries({
        predicate: (q) => q.queryKey[0] !== 'workspace' && q.queryKey[0] !== 'sso',
      })
    }
  }, [unauthorized])
  if (unauthorized || (workspace.data && 'sign_in_path' in workspace.data)) {
    return (
      <Suspense
        fallback={
          <SignInScene>
            <Loading label="sign in" className="grid gap-5">
              <Skeleton className="h-9 w-3/4" />
              <Skeleton className="h-8 rounded-full" />
            </Loading>
          </SignInScene>
        }
      >
        <SignIn
          pending={workspace.isFetching}
          error={
            hasToken() ? (workspace.error ?? new Error('Could not sign in with this token.')) : null
          }
        />
      </Suspense>
    )
  }
  if (workspace.error) {
    return (
      <main>
        <Notice error={workspace.error} retry={() => void workspace.refetch()} />
      </main>
    )
  }
  if (!workspace.data) {
    return <WorkspaceSkeleton />
  }
  return (
    <WorkspaceContext value={workspace.data}>
      <Shell key={audience(workspace.data)} workspace={workspace.data} />
    </WorkspaceContext>
  )
}

export const start = async (root: HTMLElement) => {
  const mount = createRoot(root)
  if (returningFromSignIn) {
    mount.render(<WorkspaceSkeleton />)
    try {
      await (await import('./auth')).complete()
    } catch {
      mount.render(
        <Notice
          error={new Error('Sign-in did not complete.')}
          retry={() => location.replace(location.pathname)}
        />,
      )
      return
    }
  } else if (canResume()) {
    mount.render(<WorkspaceSkeleton />)
    if (await import('./auth').then((auth) => auth.resume()).catch(() => false)) {
      return
    }
  }
  mount.render(
    <QueryClientProvider client={client}>
      <App />
    </QueryClientProvider>,
  )
}
