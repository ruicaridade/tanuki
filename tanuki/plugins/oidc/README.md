# OpenID Connect

Install `tanuki[oidc]` and enable `oidc`. Set `TANUKI_OIDC_ISSUER` and `TANUKI_OIDC_AUDIENCE` for the tokens your application accepts. API clients send a bearer token in the `Authorization` header.

For browser sign-in, set `TANUKI_OIDC_BROWSER_CLIENT_ID`. The dashboard can then read the issuer, audience and client ID from `GET /plugins/oidc/browser`. See [OIDC settings](settings.py) to change the email claim or cache lifetimes.
