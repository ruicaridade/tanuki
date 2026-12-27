const params = new URLSearchParams(location.search)
const signedInKey = 'tanuki-signed-in'

export const returningFromSignIn = params.has('state') && (params.has('code') || params.has('error'))
export const canResume = () => !returningFromSignIn && localStorage.getItem(signedInKey) === 'yes'
export const rememberSignIn = () => localStorage.setItem(signedInKey, 'yes')
export const forgetSignIn = () => localStorage.removeItem(signedInKey)
