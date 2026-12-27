import { client, setToken } from './api'
import { forgetSignIn } from './signInReturn'

export const signOut = async (logoutPath: string | null) => {
  setToken('')
  forgetSignIn()
  client.clear()
  const ended = await import('./auth').then((auth) => auth.endProviderSession()).catch(() => false)
  if (ended) {
    return
  }
  const destination = new URL(logoutPath ?? location.pathname, location.origin)
  location.replace(destination.origin === location.origin ? destination.href : location.origin)
}
