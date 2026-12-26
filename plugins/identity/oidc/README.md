# OpenID Connect

Add `oidc` to `TANUKI_PLUGINS`. Set `TANUKI_OIDC_ISSUER` and `TANUKI_OIDC_AUDIENCE` for the tokens your application accepts. API clients send a bearer token in the `Authorization` header.

For browser sign-in, set `TANUKI_OIDC_BROWSER_CLIENT_ID`. The dashboard can then read the issuer, audience and client ID from `GET /plugins/oidc/browser` and signs people in with the authorization code flow and PKCE. The browser needs to reach the issuer and the token endpoint, so the dashboard allows connections to those two origins. See [OIDC settings](src/settings.rs) to change the email claim or cache lifetimes.

The issuer must use `https`. A provider on `localhost` or another loopback address may use `http`. Tanuki doesn't follow redirects from the provider.

When Core can't reach the issuer at its public address, for example because both run behind the same proxy, set `TANUKI_OIDC_INTERNAL_URL` to an address that stands for the issuer, such as `http://sign-in:5556/sign-in`. Core then reads the provider's documents and keys there. Whoever can answer at that address can sign in as anyone, so use plain HTTP only on a private container network.

Someone's email address counts only when the provider says it is verified, with `email_verified` in the token or in the userinfo response. If your provider never sends `email_verified` and you trust its addresses, set `TANUKI_OIDC_TRUST_UNVERIFIED_EMAILS=true`. An address the provider marks as unverified is refused either way.

Tanuki verifies each token against the provider's published signing keys. It accepts RS256, RS384, RS512, PS256, PS384, PS512, ES256, ES384 and EdDSA. A token stays valid until it expires, so issue short-lived ones.
