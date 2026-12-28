import { queryOptions } from '@tanstack/react-query'

import { base, client, keys, request, type Workspace } from './api'
import { loadExtensions } from './extensions/loader'
import { prefetchPage, preloadPage } from './extensions/registry'
import { readRoute } from './navigation'
import { besidePage, sidebar } from './sidebarPanel'

type Session = Workspace | { sign_in_path: string | null }
export const audience = (session: Session | undefined) => {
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
  const [key, item, action] = readRoute()
  const route = { item, action }
  const page = preloadPage(key, route)
  const panel = besidePage.matches() ? sidebar.preload().catch(() => undefined) : undefined
  const next = await request<Session>(base + '/workspace')
  const previous = client.getQueryData<Session>(keys.workspace)
  if (previous && audience(previous) !== audience(next)) {
    client.removeQueries({ predicate: (q) => q.queryKey[0] !== 'workspace' && q.queryKey[0] !== 'sso' })
  }
  if ('user' in next) {
    if (!audience(previous)) {
      prefetchPage(next, key, route)
    }
    await Promise.all([loadExtensions(next), page, panel])
  }
  return next
}

export const workspaceQuery = queryOptions({
  queryKey: keys.workspace,
  queryFn: loadWorkspace,
  refetchInterval: 60000,
})
