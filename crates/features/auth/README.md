# Signing people in

Each way to sign in is a module of this crate and is enabled on its own in `TANUKI_PLUGINS`. To add one, copy a folder in `src`, declare it in `src/lib.rs` and name it for the dashboard in `dashboard/<name>/identity.ts`. Core tells whose an event is by its crate, so a method that needs events gets a crate of its own.

## OpenID Connect

Add `oidc` to `TANUKI_PLUGINS`. Set `TANUKI_OIDC_ISSUER` and `TANUKI_OIDC_AUDIENCE` for the tokens your application accepts. API clients send a bearer token in the `Authorization` header.

For browser sign-in, set `TANUKI_OIDC_BROWSER_CLIENT_ID`. The dashboard can then read the issuer, audience and client ID from `GET /plugins/oidc/browser` and signs people in with the authorization code flow and PKCE. The browser needs to reach the issuer and the token endpoint, so the dashboard allows connections to those two origins. See [OIDC settings](src/oidc/settings.rs) to change the email claim or cache lifetimes.

The issuer must use `https`. A provider on `localhost` or another loopback address may use `http`. Tanuki doesn't follow redirects from the provider.

When Core can't reach the issuer at its public address, for example because both run behind the same proxy, set `TANUKI_OIDC_INTERNAL_URL` to an address that stands for the issuer, such as `http://sign-in:5556/sign-in`. Core then reads the provider's documents and keys there. Whoever can answer at that address can sign in as anyone, so use plain HTTP only on a private container network.

Someone's email address counts only when the provider says it is verified, with `email_verified` in the token or in the userinfo response. If your provider never sends `email_verified` and you trust its addresses, set `TANUKI_OIDC_TRUST_UNVERIFIED_EMAILS=true`. An address the provider marks as unverified is refused either way.

Tanuki verifies each token against the provider's published signing keys. It accepts RS256, RS384, RS512, PS256, PS384, PS512, ES256, ES384 and EdDSA. A token stays valid until it expires, so issue short-lived ones.

## Cloudflare Access

List `cloudflare_access` in `TANUKI_PLUGINS` and describe the Access application:

| Variable | Value |
| --- | --- |
| `TANUKI_CLOUDFLARE_ACCESS_TEAM` | The team's slug, as in `acme` for `acme.cloudflareaccess.com` |
| `TANUKI_CLOUDFLARE_ACCESS_HOSTNAME` | The protected hostname |
| `TANUKI_CLOUDFLARE_ACCESS_AUDIENCE` | The application's audience tag |

The plugin reads the `Cf-Access-Jwt-Assertion` header on the configured host and verifies the assertion against the team’s signing keys. Requests carrying both the assertion and an `Authorization` header are rejected. A request without an assertion is left to the other sign-in plugins, so list `oidc` too if API clients reach Core around Access.

With an assertion, a write must come from the configured host, and another site can only link to Tanuki, not load from it.
