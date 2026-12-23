# OpenID Connect

Add `oidc` to `TANUKI_PLUGINS`. Set `TANUKI_OIDC_ISSUER` and `TANUKI_OIDC_AUDIENCE` for the tokens your application accepts. API clients send a bearer token in the `Authorization` header.

For browser sign-in, set `TANUKI_OIDC_BROWSER_CLIENT_ID`. The dashboard can then read the issuer, audience and client ID from `GET /plugins/oidc/browser` and signs people in with the authorization code flow and PKCE. The browser needs to reach the issuer and the token endpoint, so the dashboard allows connections to those two origins. See [OIDC settings](src/settings.rs) to change the email claim or cache lifetimes.

Tanuki verifies each token against the provider's published signing keys. It accepts RS256, RS384, RS512, PS256, PS384, PS512, ES256, ES384 and EdDSA. A token stays valid until it expires, so issue short-lived ones.
