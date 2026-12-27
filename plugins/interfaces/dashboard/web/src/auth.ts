import { ErrorResponse, InMemoryWebStorage, UserManager, WebStorageStateStore } from 'oidc-client-ts'
import { base, request, setToken } from './api'
import { forgetSignIn, rememberSignIn } from './signInReturn'

const needsPerson = new Set([
  'login_required',
  'interaction_required',
  'consent_required',
  'account_selection_required',
])
let session: UserManager | undefined

type Options = { issuer: string; client_id: string; audience: string }
export const settings = async () => {
  const { sign_in_path: path } = await request<{ sign_in_path: string | null }>(base + '/sign-in')
  return path === null ? null : request<Options | null>(location.origin + path)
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
    stateStore: new WebStorageStateStore({ store: sessionStorage }),
    userStore: new WebStorageStateStore({ store: new InMemoryWebStorage() }),
  })
export const login = (o: Options) =>
  manager(o).signinRedirect({ nonce: crypto.randomUUID(), state: location.hash })
export const resume = async () => {
  const options = await settings()
  if (!options) {
    return false
  }
  await manager(options).signinRedirect({
    nonce: crypto.randomUUID(),
    state: location.hash,
    prompt: 'none',
    redirectMethod: 'replace',
  })
  return true
}
const restorePage = (state: unknown) => {
  const page = typeof state === 'string' && state.startsWith('#/') ? state : ''
  history.replaceState(null, '', location.pathname + page)
}
export const complete = async () => {
  const options = await settings()
  if (!options) {
    throw new Error('Single sign-on is unavailable.')
  }
  const provider = manager(options)
  try {
    const user = await provider.signinRedirectCallback()
    session = provider
    setToken(user.access_token)
    rememberSignIn()
    restorePage(user.state)
  } catch (error) {
    forgetSignIn()
    if (!(error instanceof ErrorResponse && error.error && needsPerson.has(error.error))) {
      throw error
    }
    restorePage(error.state)
  }
}
export const endProviderSession = async () => {
  if (!session || !(await session.metadataService.getEndSessionEndpoint())) {
    return false
  }
  await session.signoutRedirect({ redirectMethod: 'replace' })
  return true
}
