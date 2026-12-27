const params = new URLSearchParams(location.search)

export const returningFromSignIn = params.has('state') && (params.has('code') || params.has('error'))
