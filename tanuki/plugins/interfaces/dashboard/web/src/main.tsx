import { WorkspaceContext } from './extensions/context'
import { loadExtensions } from './extensions/loader'
import { WorkspaceSkeleton } from './WorkspaceSkeleton'
import { Skeleton } from '@/components/ui/skeleton'
import { Loading } from '@/ui/Loading'
import { createRoot } from 'react-dom/client'
import { lazy, Suspense, useEffect } from 'react'
import { QueryClientProvider, useQuery } from '@tanstack/react-query'
import { ApiError, base, client, hasToken, keys, request, type Workspace } from './api'
import { Notice } from './ui/Notice'
import { Shell } from './Shell'
import './styles.css'
import './theme'

const SignIn = lazy(() => import('./SignIn').then((m) => ({ default: m.SignIn })))

type Session = Workspace | { oidc: boolean }
const audience = (session: Session | undefined) => {
  if (!session || !('user' in session)) {
    return ''
  }
  return [
    session.user.id,
    session.user.admin,
    ...session.plugins,
    ...(session.extensions ?? []).map((item) => item.entry),
    ...session.bots.map((bot) => bot.id + ':' + bot.level),
  ].join('/')
}
const loadWorkspace = async () => {
  const next = await request<Session>(base + '/workspace' + (hasToken() ? '?signed_in=1' : ''))
  const previous = client.getQueryData<Session>(keys.workspace)
  if (previous && audience(previous) !== audience(next)) {
    client.removeQueries({ predicate: (q) => q.queryKey[0] !== 'workspace' && q.queryKey[0] !== 'sso' })
  }
  if ('user' in next) {
    await loadExtensions(next)
  }
  return next
}
const App = () => {
  const workspace = useQuery({
    queryKey: keys.workspace,
    queryFn: loadWorkspace,
    refetchInterval: 60000,
  })
  const unauthorized = workspace.error instanceof ApiError && workspace.error.status === 401
  useEffect(() => {
    if (unauthorized) {
      client.removeQueries({
        predicate: (q) => q.queryKey[0] !== 'workspace' && q.queryKey[0] !== 'sso',
      })
    }
  }, [unauthorized])
  if (unauthorized || (workspace.data && 'oidc' in workspace.data)) {
    return (
      <Suspense
        fallback={
          <main className="grid min-h-dvh place-items-center bg-sidebar p-5">
            <Loading
              label="sign in"
              className="grid w-full max-w-sm gap-5 overflow-hidden rounded-xl border bg-card pb-7"
            >
              <Skeleton className="h-32 rounded-none" />
              <Skeleton className="mx-7 h-8 w-1/2" />
              <Skeleton className="mx-7 h-9" />
            </Loading>
          </main>
        }
      >
        <SignIn
          oidc={workspace.data && 'oidc' in workspace.data ? workspace.data.oidc : true}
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
const root = document.getElementById('root')
if (root) {
  const mount = createRoot(root)
  const start = async () => {
    const params = new URLSearchParams(location.search)
    if (params.has('state') && (params.has('code') || params.has('error'))) {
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
    }
    mount.render(
      <QueryClientProvider client={client}>
        <App />
      </QueryClientProvider>,
    )
  }
  void start()
}
