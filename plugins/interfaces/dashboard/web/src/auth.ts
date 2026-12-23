import { InMemoryWebStorage, UserManager, WebStorageStateStore } from 'oidc-client-ts'
import { base, request, setToken } from './api'
type Options = { issuer: string; client_id: string; audience: string }
export const settings = async () => {
  const { sign_in_path: path } = await request<{ sign_in_path: string | null }>(base + '/sign-in')
  return path === null ? null : request<Options | null>(path)
}
const manager = (o: Options) =>
  new UserManager({
    authority: o.issuer,
    client_id: o.client_id,
    redirect_uri: location.origin + import.meta.env.BASE_URL,
    response_type: 'code',
    scope: 'openid email profile',
    extraQueryParams: { audience: o.audience },
    automaticSilentRenew: false,
    monitorSession: false,
    userStore: new WebStorageStateStore({ store: new InMemoryWebStorage() }),
  })
export const login = (o: Options) => manager(o).signinRedirect({ nonce: crypto.randomUUID() })
export const complete = async () => {
  const options = await settings()
  if (!options) {
    throw new Error('Single sign-on is unavailable.')
  }
  const user = await manager(options).signinRedirectCallback()
  setToken(user.access_token)
  history.replaceState(null, '', location.pathname)
}
