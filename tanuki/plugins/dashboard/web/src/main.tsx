import { createRoot } from 'react-dom/client'
import { lazy, Suspense, useEffect, useState } from 'react'
import { QueryClientProvider, useQuery } from '@tanstack/react-query'
import { ApiError, base, client, hasToken, keys, request, type Workspace } from './api'
import { Notice } from './ui/Notice'
import { Shell } from './Shell'
import { threadList } from './chat/threads'
import './styles.css'

const SignIn = lazy(() => import('./SignIn').then((m) => ({ default: m.SignIn })))
const loading = <Notice loading>Opening your workspace…</Notice>
type Session = Workspace | { oidc: boolean }
const audience = (session: Session | undefined) => {
  if (!session || !('user' in session)) {
    return ''
  }
  return [
    session.user.id,
    session.user.admin,
    ...session.bots.map((bot) => bot.id + ':' + bot.level),
  ].join('/')
}
const loadWorkspace = async () => {
  const next = await request<Session>(base + '/workspace' + (hasToken() ? '?signed_in=1' : ''))
  const previous = client.getQueryData<Session>(keys.workspace)
  if (previous && audience(previous) !== audience(next)) {
    client.removeQueries({ predicate: (q) => q.queryKey[0] !== 'workspace' && q.queryKey[0] !== 'sso' })
  }
  if (!previous && 'user' in next && location.hash.split('/')[1] === 'chat') {
    void client.prefetchInfiniteQuery(threadList(next.user.id))
  }
  return next
}
const App = () => {
  const workspace = useQuery({
    queryKey: keys.workspace,
    queryFn: loadWorkspace,
    refetchInterval: 60000,
  })
  const [light, setLight] = useState(() => localStorage.getItem('tanuki-theme') === 'light')
  useEffect(() => {
    document.documentElement.classList.toggle('light', light)
    localStorage.setItem('tanuki-theme', light ? 'light' : 'dark')
  }, [light])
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
      <Suspense fallback={loading}>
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
    return loading
  }
  return (
    <Shell
      key={audience(workspace.data)}
      workspace={workspace.data}
      light={light}
      onTheme={() => setLight(!light)}
    />
  )
}
const root = document.getElementById('root')
if (root) {
  const mount = createRoot(root)
  const start = async () => {
    const params = new URLSearchParams(location.search)
    if (params.has('state') && (params.has('code') || params.has('error'))) {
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
